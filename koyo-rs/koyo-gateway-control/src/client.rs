//! A blocking client of the gateway's local socket (`protocol`): one request at a time, each
//! answered before the next; or, once watching, the gateway's state as it changes; or, once
//! asking a host to update, what it says; or, once following records, each change to them. The
//! app, the `koyo remote` commands and the tests use it.

use std::fmt;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use koyo_gateway_wire::contents::{self, ReceiveError};
use koyo_gateway_wire::framing::{self, FrameError};
use koyo_gateway_wire::records::{Bytes, Key, Kind, PAGE, Record};
use koyo_gateway_wire::update::{self, Said};
use koyo_gateway_wire::{DeviceId, Secret, Service, Sha256};
use serde::de::DeserializeOwned;

use crate::paths::GatewayDir;
use crate::protocol::{
    self, Code, DAEMON_VERSION, Failure, Followed, Joined, LocalHello, Member, Page, Put, Request,
    Snapshot, Status, Welcome, Writes,
};

#[derive(Debug)]
pub enum ClientError {
    Frame(FrameError),
    /// The gateway did what it could and says what stopped it.
    Failed(Failure),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClientError::Frame(error) => write!(f, "{error}"),
            ClientError::Failed(failure) => write!(f, "{failure}"),
        }
    }
}

impl std::error::Error for ClientError {}

/// Why [`Client::contents`] didn't write the contents whole: the gateway's answer to asking
/// for them, or the pieces that came after it.
#[derive(Debug)]
pub enum ContentsError {
    Asked(ClientError),
    Receive(ReceiveError),
}

impl fmt::Display for ContentsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ContentsError::Asked(error) => write!(f, "{error}"),
            ContentsError::Receive(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ContentsError {}

impl From<ClientError> for ContentsError {
    fn from(error: ClientError) -> Self {
        ContentsError::Asked(error)
    }
}

impl From<FrameError> for ClientError {
    fn from(error: FrameError) -> Self {
        ClientError::Frame(error)
    }
}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Frame(FrameError::from(error))
    }
}

/// What [`Client::write`] says of a key.
#[derive(Clone, Copy, Debug)]
pub enum Writing<'a> {
    Bytes(&'a Bytes),
    /// Contents, which the gateway keeps apart by their hash; `executable` when they're a file
    /// that runs as a program.
    Contents {
        contents: &'a [u8],
        executable: bool,
    },
    Removed,
}

impl Writing<'_> {
    fn put(&self) -> Put {
        match *self {
            Writing::Bytes(bytes) => Put::Bytes(bytes.clone()),
            Writing::Contents {
                contents,
                executable,
            } => Put::Contents {
                size: contents.len() as u64,
                executable,
            },
            Writing::Removed => Put::Removed,
        }
    }
}

/// A connection to the gateway that said hello.
pub struct Client {
    stream: UnixStream,
    welcome: Welcome,
}

impl Client {
    /// Connects to the gateway in `dir`.
    pub fn connect(dir: &GatewayDir) -> Result<Client, ClientError> {
        Client::over(koyo_daemon::connect(&dir.socket())?)
    }

    fn over(stream: UnixStream) -> Result<Client, ClientError> {
        framing::write(
            &stream,
            &LocalHello {
                version: DAEMON_VERSION,
            },
        )?;
        let welcome = framing::read(&stream)?;
        Ok(Client { stream, welcome })
    }

    /// What the daemon said to the hello: its version and its release.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    pub fn status(&mut self) -> Result<Status, ClientError> {
        self.request(&Request::Status)
    }

    /// A code good for `lifetime`; this device a main machine from then on if `records`, as
    /// for a code Koyo's window shows.
    pub fn mint_code(&mut self, lifetime: Duration, records: bool) -> Result<Code, ClientError> {
        self.request(&Request::MintCode { lifetime, records })
    }

    /// Joins the pool of the gateway at `address` with the code it showed; following it as this
    /// device's main machine if `follows`.
    pub fn join(
        &mut self,
        address: SocketAddr,
        code: Secret,
        follows: bool,
    ) -> Result<Joined, ClientError> {
        self.request(&Request::Join {
            address,
            code,
            follows,
        })
    }

    pub fn pool(&mut self) -> Result<Vec<Member>, ClientError> {
        self.request(&Request::Pool)
    }

    pub fn remove(&mut self, device: DeviceId) -> Result<(), ClientError> {
        self.request(&Request::Remove { device })
    }

    /// Stops the daemon.
    pub fn stop(mut self) -> Result<(), ClientError> {
        self.request(&Request::Stop)
    }

    /// Turns the option to keep the Mac awake while it is plugged in on or off.
    pub fn stay_awake(&mut self, on: bool) -> Result<(), ClientError> {
        self.request(&Request::StayAwake { on })
    }

    /// Reaches `service` on `host`: the stream returned speaks that service's protocol.
    pub fn open(mut self, host: DeviceId, service: Service) -> Result<UnixStream, ClientError> {
        self.request::<()>(&Request::Connect { host, service })?;
        Ok(self.stream)
    }

    /// Asks `host` to update as `request` says: what it says, frame by frame, until it's done or
    /// its gateway restarts into the release.
    pub fn update(
        mut self,
        host: DeviceId,
        request: update::Request,
    ) -> Result<Updating, ClientError> {
        self.request::<()>(&Request::Update { host, request })?;
        Ok(Frames {
            first: None,
            stream: Some(self.stream),
        })
    }

    /// Follows the gateway's state: the snapshots yield the whole of it now, then the whole again
    /// each time it changes, until the connection ends.
    pub fn watch(mut self) -> Result<Snapshots, ClientError> {
        let first = self.request(&Request::Watch)?;
        Ok(Frames {
            first: Some(first),
            stream: Some(self.stream),
        })
    }

    /// Writes a record of `key` (`Request::Write`): the record of it the gateway holds now.
    pub fn write(&mut self, key: Key, writing: Writing<'_>) -> Result<Record, ClientError> {
        let mut held = self.write_all(&[(key, writing)])?;
        held.pop().ok_or_else(|| {
            ClientError::Frame(FrameError::Codec("the gateway said no record back".to_owned()))
        })
    }

    /// Writes the records `writes` say, together (`Request::Write`), a page at a time: the
    /// record of each key the gateway holds now, in order.
    pub fn write_all(&mut self, writes: &[(Key, Writing<'_>)]) -> Result<Vec<Record>, ClientError> {
        framing::write(&self.stream, &Request::Write)?;
        let mut pages: Vec<&[(Key, Writing<'_>)]> = writes.chunks(PAGE).collect();
        if pages.is_empty() {
            pages.push(&[]);
        }
        let last = pages.len() - 1;
        for (n, page) in pages.into_iter().enumerate() {
            let writes = (page.iter())
                .map(|(key, writing)| protocol::Write {
                    key: key.clone(),
                    put: writing.put(),
                })
                .collect();
            framing::write(&self.stream, &Writes { writes, last: n == last })?;
            for (_, writing) in page {
                if let Writing::Contents { contents, .. } = *writing {
                    contents::send(&self.stream, contents, contents.len() as u64)?;
                }
            }
        }
        self.reply::<()>()?;
        self.pages()
    }

    /// The records of `kind` the gateway holds now.
    pub fn records(&mut self, kind: Kind) -> Result<Vec<Record>, ClientError> {
        self.request::<()>(&Request::Records { kind })?;
        self.pages()
    }

    /// Follows the records of `kinds`: those the gateway holds now, and each change to them as
    /// the gateway takes it, until the connection ends.
    pub fn follow(mut self, kinds: Vec<Kind>) -> Result<(Vec<Record>, Following), ClientError> {
        self.request::<()>(&Request::Follow { kinds })?;
        let held = self.pages()?;
        Ok((
            held,
            Frames {
                first: None,
                stream: Some(self.stream),
            },
        ))
    }

    /// Writes the contents named `sha256` to `into`: their size.
    pub fn contents(
        &mut self,
        sha256: Sha256,
        into: &mut impl Write,
    ) -> Result<u64, ContentsError> {
        let size = self.request(&Request::Contents { sha256 })?;
        contents::receive(&self.stream, size, into).map_err(ContentsError::Receive)?;
        Ok(size)
    }

    /// The records of [`Page`] frames, up to the last.
    fn pages(&mut self) -> Result<Vec<Record>, ClientError> {
        let mut records = Vec::new();
        loop {
            let page: Page = framing::read(&self.stream)?;
            records.extend(page.records);
            if page.last {
                return Ok(records);
            }
        }
    }

    fn request<T: DeserializeOwned>(&mut self, request: &Request) -> Result<T, ClientError> {
        framing::write(&self.stream, request)?;
        self.reply()
    }

    fn reply<T: DeserializeOwned>(&mut self) -> Result<T, ClientError> {
        framing::read::<Result<T, Failure>>(&self.stream)?.map_err(ClientError::Failed)
    }
}

/// The frames the gateway sends on a connection once it was turned to them, a `T` each, after
/// `first` if there's one, until the connection ends or after the one error that ended it.
pub struct Frames<T> {
    first: Option<T>,
    /// `None` once the connection ended.
    stream: Option<UnixStream>,
}

/// The gateway's state as [`Client::watch`] follows it: each item is the whole of it, the first
/// as it was when the watch began, each after as it was once it changed. It ends when the
/// connection does, the gateway having stopped, or after the one error that ended it.
pub type Snapshots = Frames<Snapshot>;

/// What a host asked to update says, as [`Client::update`] relays it: a frame each, until the
/// connection ends, the host done or its gateway restarted, or after the one error that ended
/// it.
pub type Updating = Frames<Said>;

/// The changes to the records of a kind, as [`Client::follow`] follows them: a frame each, in
/// the order the gateway took them, until the connection ends, the gateway having stopped, or
/// after the one error that ended it.
pub type Following = Frames<Followed>;

impl<T: DeserializeOwned> Iterator for Frames<T> {
    type Item = Result<T, ClientError>;

    fn next(&mut self) -> Option<Result<T, ClientError>> {
        if let Some(first) = self.first.take() {
            return Some(Ok(first));
        }
        let read = framing::read(self.stream.as_ref()?);
        if read.is_err() {
            self.stream = None;
        }
        match read {
            Ok(frame) => Some(Ok(frame)),
            Err(FrameError::Closed) => None,
            Err(error) => Some(Err(error.into())),
        }
    }
}
