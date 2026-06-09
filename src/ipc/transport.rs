use tokio::net::TcpStream;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

pub type MessageFramed = Framed<TcpStream, LengthDelimitedCodec>;

/// Wraps a TcpStream with LengthDelimitedCodec for framed messaging.
pub fn wrap_socket(socket: TcpStream) -> MessageFramed {
    let _ = socket.set_nodelay(true);
    Framed::new(socket, LengthDelimitedCodec::new())
}
