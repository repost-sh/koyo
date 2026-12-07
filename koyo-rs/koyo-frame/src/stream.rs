//! The byte stream a client of one of Koyo's daemons speaks over, however the daemon is
//! reached: this machine's own through its local socket, or a host's through its gateway over
//! TCP, as a phone reaches every daemon. A client holds it boxed, so its own code names
//! neither.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// A connected stream, read and written, cloned into a reading and a writing half, ended from
/// either, with a deadline on each way.
pub trait Stream: Read + Write + Send + Sync + 'static {
    /// Another handle on the same connection.
    fn try_clone(&self) -> io::Result<Box<dyn Stream>>;
    fn shutdown(&self, how: Shutdown) -> io::Result<()>;
    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()>;
    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()>;
}

impl Stream for TcpStream {
    fn try_clone(&self) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(TcpStream::try_clone(self)?))
    }

    fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        TcpStream::shutdown(self, how)
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, timeout)
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        TcpStream::set_write_timeout(self, timeout)
    }
}

/// A stream held boxed, as clients hold theirs, passed on as it is.
impl Stream for Box<dyn Stream> {
    fn try_clone(&self) -> io::Result<Box<dyn Stream>> {
        self.as_ref().try_clone()
    }

    fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        self.as_ref().shutdown(how)
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.as_ref().set_read_timeout(timeout)
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.as_ref().set_write_timeout(timeout)
    }
}

#[cfg(unix)]
impl Stream for UnixStream {
    fn try_clone(&self) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(UnixStream::try_clone(self)?))
    }

    fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        UnixStream::shutdown(self, how)
    }

    fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        UnixStream::set_read_timeout(self, timeout)
    }

    fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        UnixStream::set_write_timeout(self, timeout)
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A stream through its boxed halves: what one end writes the other reads, a read
    /// deadline passes, and shutting one half down ends the other end's reads.
    fn exercise(near: Box<dyn Stream>, mut far: Box<dyn Stream>) {
        let mut writer = near.try_clone().unwrap();
        writer.write_all(b"ping").unwrap();
        let mut got = [0u8; 4];
        far.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"ping");
        far.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        far.set_write_timeout(Some(Duration::from_secs(1))).unwrap();
        let waited = far.read(&mut got).unwrap_err();
        assert!(matches!(
            waited.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ));
        writer.shutdown(Shutdown::Both).unwrap();
        far.set_read_timeout(None).unwrap();
        assert_eq!(far.read(&mut got).unwrap(), 0);
        drop(near);
    }

    #[test]
    fn a_tcp_stream_and_a_unix_one_work_the_same_boxed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (far, _) = listener.accept().unwrap();
        exercise(Box::new(near), Box::new(far));
        #[cfg(unix)]
        {
            let (near, far) = UnixStream::pair().unwrap();
            exercise(Box::new(near), Box::new(far));
        }
    }
}
