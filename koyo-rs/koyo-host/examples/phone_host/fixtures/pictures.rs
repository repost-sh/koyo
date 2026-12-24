//! What a chat's pictures are asked by, as the phone asks: all of them listed, one read, and some
//! read at a tile's size.

use std::path::PathBuf;

use koyo_agent::ids::ThreadId;
use koyo_agent::kept::Rendition;
use koyo_gateway_control::DeviceId;
use koyo_phone::Request;

pub fn requests(host: DeviceId, thread: &ThreadId) -> [Request; 3] {
    let folder = PathBuf::from("/tmp/pictures");
    [
        Request::ThreadPictures {
            host,
            thread: thread.clone(),
        },
        Request::ReadFile {
            host,
            file: "0042.png".to_owned(),
            rendition: Rendition::Screen,
            folder: folder.clone(),
        },
        Request::ReadThumbnails {
            host,
            files: vec!["0042.png".to_owned(), "0043.png".to_owned()],
            folder,
        },
    ]
}
