//! Who a call is from. The listener that took its connection decides, never the call alone: a
//! connection to a service's own socket is this machine's user's; one to its door socket is the
//! container's whose door it is; one to its forwarded socket, which only the gateway reaches,
//! carries calls each naming the device or the container the gateway took it from, in
//! [`CALLER_HEADER`]. A forwarded call that names none is refused, so there's no way for a call
//! the gateway passed on to be taken for one of this machine's.

use tonic::metadata::MetadataMap;
use tonic::{Request, Status};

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
    /// Who `request` is from, as the listener its connection came on says.
    pub fn of<T>(request: &Request<T>) -> Result<Caller, Status> {
        match request.extensions().get::<Origin>() {
            Some(Origin::Here) => Ok(Caller::Here),
            Some(Origin::Door(container)) => Ok(Caller::Container(container.clone())),
            Some(Origin::Forwarded) => forwarded(request.metadata()),
            None => Err(Status::internal(
                "the call came on none of the service's listeners",
            )),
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

/// The caller a forwarded call names, which it must.
fn forwarded(metadata: &MetadataMap) -> Result<Caller, Status> {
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

/// Whether `text` is a container's name: letters, digits and dashes.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests;
