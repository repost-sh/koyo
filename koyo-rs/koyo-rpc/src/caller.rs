//! Who a call is from. The listener that took its connection decides, never the call alone: a
//! connection to a service's own socket is this machine's user's; one to its door socket is the
//! container's whose door it is; one to its forwarded socket, which only the gateway reaches,
//! carries calls each naming the device or the container the gateway took it from, in
//! [`CALLER_HEADER`]. A forwarded call that names none is refused, so there's no way for a call
//! the gateway passed on to be taken for one of this machine's. A service is made for the
//! listener its connection came on (`crate::serve::serve`), and holds it.

use tonic::Status;
use tonic::metadata::MetadataMap;

use crate::serve::Origin;

/// The metadata a forwarded call names its caller in: `device <id>`, the device's key in hex,
/// or `container <name>`. It's read only on the forwarded socket, where the gateway writes it
/// over whatever the call came with.
pub const CALLER_HEADER: &str = "koyo-caller";

/// Who a call is from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    /// A process of this machine's user, on the service's own socket.
    Here,
    /// A device of the pool, whose key the gateway's TLS proved: the key in hex.
    Device(String),
    /// A process in a Cloud worktree's container, by its door: the container's name.
    Container(String),
}

impl Caller {
    /// Who a call with `metadata` is from, on a connection that came on the listener `origin`
    /// names: on the forwarded socket, the caller it names, which it must.
    pub fn of(origin: &Origin, metadata: &MetadataMap) -> Result<Caller, Status> {
        match origin {
            Origin::Here => Ok(Caller::Here),
            Origin::Door(container) => Ok(Caller::Container(container.clone())),
            Origin::Forwarded => Caller::forwarded(metadata),
        }
    }

    /// The caller a call passed on by the gateway names in [`CALLER_HEADER`], which it must: how
    /// a server reads the caller of a call on its forwarded socket, whatever its listeners are.
    ///
    /// # Errors
    /// `UNAUTHENTICATED` when the call names no device or container.
    pub fn forwarded(metadata: &MetadataMap) -> Result<Caller, Status> {
        let named = metadata
            .get(CALLER_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|text| text.split_once(' '));
        match named {
            Some(("device", device))
                if !device.is_empty() && device.bytes().all(|byte| byte.is_ascii_hexdigit()) =>
            {
                Ok(Caller::Device(device.to_owned()))
            }
            Some(("container", container)) if is_name(container) => {
                Ok(Caller::Container(container.to_owned()))
            }
            _ => Err(Status::unauthenticated(format!(
                "a call passed on by the gateway must name its caller in {CALLER_HEADER}"
            ))),
        }
    }

    /// How a gateway names it in [`CALLER_HEADER`], for one forwarded from elsewhere.
    pub fn header(&self) -> Option<String> {
        match self {
            Caller::Here => None,
            Caller::Device(device) => Some(format!("device {device}")),
            Caller::Container(container) => Some(format!("container {container}")),
        }
    }
}

/// Whether `text` is a container's name: letters, digits and dashes.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests;
