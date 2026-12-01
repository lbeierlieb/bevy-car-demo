//! Fetching a saved log from the server in pieces (`LogAsk::Piece`), a few asked ahead,
//! like the map.

use super::{Log, LogAsk, PIECE, pieces};
use crate::net::Connection;
use crate::net::protocol::ToServer;

/// Pieces asked for and not come yet, at most.
const WINDOW: u32 = 4;

/// A log coming: its number, its size once the first piece says, what came so far, and
/// the next piece to ask for.
#[derive(Debug)]
pub struct Fetch {
    pub id: i64,
    size: Option<u32>,
    bytes: Vec<u8>,
    next: u32,
}

impl Fetch {
    /// How much has come (0..1).
    pub fn progress(&self) -> f32 {
        self.size
            .map_or(0.0, |size| self.bytes.len() as f32 / size.max(1) as f32)
    }
}

/// Starts fetching our saved log `id` (dropping one being fetched).
pub fn open(connection: &mut Connection, id: i64) {
    connection.log_fetch = Some(Fetch {
        id,
        size: None,
        bytes: Vec::new(),
        next: 1,
    });
    connection.log_fetched = None;
    connection.say(&ToServer::Log(LogAsk::Piece { id, index: 0 }));
}

/// Piece `index` of log `id` came (of `size` bytes all told): the next ones asked for, and
/// once all are here, the log read.
pub fn piece(connection: &mut Connection, id: i64, index: u32, size: u32, bytes: Vec<u8>) {
    let Some(fetch) = connection.log_fetch.as_mut().filter(|fetch| fetch.id == id) else {
        return;
    };
    if size == 0 {
        connection.log_fetch = None;
        connection.log_fetched = Some((id, Err("That log is gone".to_string())));
        return;
    }
    let expected = fetch.bytes.len().div_ceil(PIECE) as u32;
    if index != expected || fetch.size.is_some_and(|known| known != size) {
        return;
    }
    fetch.size = Some(size);
    fetch.bytes.extend_from_slice(&bytes);
    let total = pieces(size);
    let mut asks = Vec::new();
    while fetch.next < total && fetch.next < index + 1 + WINDOW {
        asks.push(fetch.next);
        fetch.next += 1;
    }
    let done = fetch.bytes.len() >= size as usize;
    for index in asks {
        connection.say(&ToServer::Log(LogAsk::Piece { id, index }));
    }
    if done {
        let fetch = connection.log_fetch.take().expect("fetching");
        let log =
            Log::from_bytes(&fetch.bytes).ok_or_else(|| "The log couldn't be read".to_string());
        connection.log_fetched = Some((id, log));
    }
}
