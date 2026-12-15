//! Devices of the tests' own that speak the wire by hand, to do what koyo-phone's `Phone` never
//! does: claim a key they don't hold, say anything of any device, send a host any frame, fall
//! silent on a connection, or answer a call as a gateway would, told what to answer, contents
//! that aren't what was asked for among it.

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use koyo_gateway_control::contents::{self, Has, Want};
use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{
    Challenge, Description, DeviceId, Dial, DialError, Dialed, Entry, Greeting, Hello, HelloBack,
    Intent, KeyPair, Label, Proof, Secret, Side, Signature, Signer, System, Transcript, Verdict,
    WIRE, dial, random,
};

use super::{Host, WAIT, joined_by_code, release, wait_until};

/// A device that speaks the wire as a phone does; or, `claiming` a key it doesn't hold, as an
/// impostor would; or, `keeping_records`, as a gateway does; or, `listening_at` an address, as a
/// gateway says it does.
pub struct Device {
    key: KeyPair,
    claims: Option<DeviceId>,
    /// Where it says its gateway listens; `None` for a phone.
    listens: Option<SocketAddr>,
    /// Whether its control connections say it keeps the pool's records; a phone doesn't.
    keeps_records: bool,
}

impl Device {
    pub fn new() -> Device {
        Device {
            key: KeyPair::from_seed(&random().unwrap()).unwrap(),
            claims: None,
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

    pub fn claiming(device: DeviceId) -> Device {
        Device {
            claims: Some(device),
            ..Device::new()
        }
    }

    pub fn listening_at(address: SocketAddr) -> Device {
        Device {
            listens: Some(address),
            ..Device::keeping_records()
        }
    }

    /// What its control connection is for, as its hello says.
    pub fn control(&self) -> Intent {
        Intent::Control {
            keeps_records: self.keeps_records,
        }
    }

    /// The device on itself, as its hello says.
    pub fn entry(&self) -> Entry {
        self.says(self.listens, 1)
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

    /// Joins `host`'s pool with a code it shows; the control connection the call opened, read
    /// with a deadline.
    pub fn join(&self, host: &Host) -> TcpStream {
        let code = host.code();
        let (control, joined) = self.call(host.address(), self.control(), Some(code.secret));
        assert!(
            joined.as_ref().is_ok_and(joined_by_code),
            "the code didn't let the device join: {joined:?}"
        );
        control.set_read_timeout(Some(WAIT)).unwrap();
        control
    }

    /// Calls the gateway at `address` for `intent`, presenting `code` if any.
    pub fn call(
        &self,
        address: SocketAddr,
        intent: Intent,
        code: Option<Secret>,
    ) -> (TcpStream, Result<Dialed, DialError>) {
        let stream = TcpStream::connect(address).unwrap();
        let dialed = dial(
            &stream,
            Dial {
                signer: self,
                release: &release(),
                intent,
                entry: self.entry(),
                expect: None,
                code,
            },
        );
        (stream, dialed)
    }
}

impl Signer for Device {
    fn device(&self) -> DeviceId {
        self.claims.unwrap_or_else(|| self.key.device())
    }

    fn sign(&self, message: &[u8]) -> Signature {
        self.key.sign(message)
    }
}

/// What a gateway of the tests' own answers a call with.
#[derive(Clone)]
pub enum Answer {
    /// Its greeting alone: it speaks another wire number.
    Greeting(Greeting),
    /// The host's half of the hello, admitting the caller: it speaks this one.
    Admit,
    /// The host's half of the hello, admitting the caller, then these bytes for whatever
    /// contents it wants, until it ends the connection.
    Serve(Arc<Vec<u8>>),
}

/// A member whose gateway is the test's own, answering each call as it's told to.
pub struct FakeHost {
    pub device: Arc<Device>,
    answer: Arc<Mutex<Answer>>,
    /// A word each time a call was answered and ended.
    answered: Receiver<()>,
}

impl FakeHost {
    /// Joins `host`'s pool with a code, saying its gateway listens where the test's does.
    pub fn join(host: &Host, answer: Answer) -> FakeHost {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let device = Arc::new(Device::listening_at(listener.local_addr().unwrap()));
        let answer = Arc::new(Mutex::new(answer));
        let (ended, answered) = channel();
        std::thread::spawn({
            let device = Arc::clone(&device);
            let answer = Arc::clone(&answer);
            move || {
                for stream in listener.incoming().flatten() {
                    let told = answer.lock().unwrap().clone();
                    let _ = answer_call(&device, stream, told);
                    let _ = ended.send(());
                }
            }
        });
        let code = host.code();
        let (control, joined) = device.call(host.address(), device.control(), Some(code.secret));
        assert!(joined.is_ok_and(|dialed| joined_by_code(&dialed)));
        drop(control);
        FakeHost {
            device,
            answer,
            answered,
        }
    }

    /// Waits until a call to it was answered and ended.
    pub fn answered(&self) {
        self.answered
            .recv_timeout(WAIT)
            .unwrap_or_else(|error| panic!("no call to the test's gateway ended: {error}"));
    }

    pub fn key(&self) -> DeviceId {
        self.device.device()
    }

    pub fn answer(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }
}

/// Answers the call on `stream` as `answer` says.
fn answer_call(device: &Device, stream: TcpStream, answer: Answer) -> Result<(), FrameError> {
    let held = Held::over(stream)?;
    match answer {
        Answer::Greeting(greeting) => framing::write(&held.stream, &greeting),
        Answer::Admit => {
            held.prove(device)?;
            held.admit(device)
        }
        Answer::Serve(bytes) => {
            held.prove(device)?;
            held.admit(device)?;
            loop {
                let _: Want = match framing::read(&held.stream) {
                    Ok(want) => want,
                    Err(FrameError::Closed) => return Ok(()),
                    Err(error) => return Err(error),
                };
                let size = bytes.len() as u64;
                framing::write(&held.stream, &Has::Contents { size })?;
                contents::send(&held.stream, &bytes[..], size)?;
            }
        }
    }
}

/// A call to a gateway of the test's own, held in its hello: the caller's hello read, nothing
/// answered yet, so the test sets when each step of the rest happens.
pub struct Held {
    pub stream: TcpStream,
    pub hello: Hello,
}

impl Held {
    /// The next call `listener` takes, held.
    pub fn take(listener: &TcpListener) -> Held {
        listener.set_nonblocking(true).unwrap();
        let mut taken = None;
        wait_until("a call to the test's own gateway", || {
            taken = listener.accept().ok();
            taken.is_some()
        });
        let (stream, _) = taken.unwrap();
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        Held::over(stream).unwrap()
    }

    /// The call on `stream`, held once its hello is read.
    pub fn over(stream: TcpStream) -> Result<Held, FrameError> {
        let hello = framing::read(&stream)?;
        Ok(Held { stream, hello })
    }

    /// Proves `host`'s key to the caller, as the gateway it called, and reads the caller's
    /// proof: all of the hello but its verdict.
    pub fn prove(&self, host: &Device) -> Result<(), FrameError> {
        let transcript = Transcript {
            caller: self.hello.key,
            caller_address: self.stream.peer_addr()?,
            host: host.device(),
            host_address: self.stream.local_addr()?,
        };
        framing::write(
            &self.stream,
            &HelloBack {
                wire: WIRE,
                release: release(),
                key: host.device(),
                challenge: Challenge::from_bytes([3; 32]),
                proof: host.sign(&transcript.message(
                    Label::Hello,
                    Side::Host,
                    &self.hello.challenge,
                )),
            },
        )?;
        let _proof: Proof = framing::read(&self.stream)?;
        Ok(())
    }

    /// Admits the caller as a member, with `host`'s entry: the connection goes on.
    pub fn admit(&self, host: &Device) -> Result<(), FrameError> {
        framing::write(&self.stream, &Verdict::Admitted(host.entry()))
    }
}
