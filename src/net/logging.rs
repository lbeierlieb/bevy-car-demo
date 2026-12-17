//! ECU logs on the server (see `crate::logs`): each player's recorder samples the server's
//! own copy of their car, so the log is the real one and nothing big comes up from the
//! game (but a dyno run's, taken from the game's copy on the rollers that shows the
//! server's run: see `LogAsk::Upload`).
//! One log not saved yet is held per player until it's saved, thrown away or a new one
//! starts. Saved ones are an account's in the database (`logs` table; the list is read on
//! logging in, the samples when asked for) or, a guest's, here for the session. A log is
//! fetched in pieces (`LogAsk::Piece`), like the map.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use bevy::prelude::*;

use super::protocol::ToClient;
use super::server::{Peer, Server};
use super::wire::Blob;
use crate::logs::{
    Log, LogAsk, LogInfo, LogJob, LogReply, LogStatus, MOST_BYTES, MOST_LOGS, MOST_SECONDS,
    Recorder, piece,
};
use crate::spec::CarSpec;

/// The most pieces of saved logs a player may have asked for and not been sent yet.
const MOST_ASKED: usize = 16;

/// A player's logging: the recorder running (with the log's info so far and what the car
/// was built of when it started), the log not saved yet (its info and packed samples),
/// the saved logs, and what's being fetched.
#[derive(Default)]
pub struct Logging {
    recording: Option<(Recorder, LogInfo, CarSpec)>,
    unsaved: Option<(LogInfo, Vec<u8>)>,
    /// The saved logs, the oldest first (an account's as the database last said).
    pub(super) saved: Vec<LogInfo>,
    /// A guest's logs' samples, by number, and the next number.
    kept: HashMap<i64, Arc<Vec<u8>>>,
    next: i64,
    /// Saves and deletes the database hasn't answered yet.
    waiting: usize,
    /// The saved log last read from the database (its number and samples), the one being
    /// read, and the pieces asked for and not sent yet.
    open: Option<(i64, Arc<Vec<u8>>)>,
    loading: Option<i64>,
    asked: VecDeque<(i64, u32)>,
    /// A dyno run's log coming up in pieces.
    upload: Vec<u8>,
}

/// Milliseconds since 1970 (the server's clock).
pub fn now_ms() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |d| d.as_millis() as i64)
    }
    #[cfg(target_arch = "wasm32")]
    0
}

impl Logging {
    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The log not saved yet, if there's one.
    pub fn unsaved(&self) -> Option<&(LogInfo, Vec<u8>)> {
        self.unsaved.as_ref()
    }

    /// The recorder's log so far (for tests).
    #[cfg(test)]
    pub fn recorder(&self) -> Option<&Recorder> {
        self.recording.as_ref().map(|(recorder, ..)| recorder)
    }

    fn status(&self, said: Option<String>) -> LogStatus {
        LogStatus {
            recording: (self.recording.as_ref()).map(|(recorder, ..)| recorder.log.seconds()),
            unsaved: self.unsaved.as_ref().map(|(info, _)| info.clone()),
            saved: self.saved.clone(),
            said,
        }
    }

    /// Stops recording: the log so far is the one not saved yet.
    fn stop(&mut self) {
        let Some((recorder, info, _)) = self.recording.take() else {
            return;
        };
        self.unsaved = Some(finished(info, &recorder.log));
    }
}

/// `info` filled in for `log`, and its packed samples.
fn finished(mut info: LogInfo, log: &Log) -> (LogInfo, Vec<u8>) {
    let bytes = log.to_bytes();
    info.seconds = log.seconds();
    info.size = bytes.len() as u32;
    (info, bytes)
}

/// The info a log of `spec`'s `car` starts with.
fn info_of(spec: &CarSpec, car: &crate::car::Car, tune: Option<String>) -> LogInfo {
    let hardware = &car.setup.engine.build.hardware;
    LogInfo {
        id: 0,
        created: now_ms(),
        car: car.setup.name.clone(),
        engine: hardware.name.clone(),
        engine_print: crate::physics::engine::maps::fingerprint(hardware),
        ecu: spec.parts.ecu_def().name.clone(),
        tune: tune.and_then(|tune| crate::tunes::clean_name(&tune)),
        ..LogInfo::default()
    }
}

/// Tells the player where their logs are, with what's to be said about them.
pub fn tell(peer: &mut Peer, said: Option<String>) {
    let status = peer.logging.status(said);
    peer.tell(&ToClient::Logging(status));
}

/// What a player asks of their logs (with an account, the database does the saving).
pub fn ask(peer: &mut Peer, ask: LogAsk, accounts: Option<&super::accounts::Accounts>) {
    let accounts = accounts.zip(peer.account);
    match ask {
        LogAsk::Start { tune } => {
            let started = match (peer.shadow.spec(), peer.shadow.latest()) {
                _ if peer.shadow.away() => Err("Logs are recorded while driving"),
                (Some(spec), Some(car)) => match Recorder::start(car) {
                    Some(recorder) => Ok((recorder, info_of(spec, car, tune), spec.clone())),
                    None => Err(crate::logs::why_not(car).unwrap_or_default()),
                },
                _ => Err("There's no car to log"),
            };
            match started {
                Ok(recording) => {
                    // (A log not saved yet goes.)
                    peer.logging.unsaved = None;
                    peer.logging.recording = Some(recording);
                    tell(peer, None);
                }
                Err(why) => tell(peer, Some(why.to_string())),
            }
        }
        LogAsk::Stop => {
            peer.logging.stop();
            tell(peer, None);
        }
        LogAsk::Save { note } => {
            let logging = &mut peer.logging;
            let said = match logging.unsaved.take() {
                None => "There's no log to save".to_string(),
                Some(unsaved) if logging.saved.len() + logging.waiting >= MOST_LOGS => {
                    logging.unsaved = Some(unsaved);
                    format!("{MOST_LOGS} logs at most: delete one to save this one")
                }
                Some((mut info, data)) => {
                    info.note = crate::logs::clean_note(&note);
                    match accounts {
                        Some((accounts, account)) => {
                            logging.waiting += 1;
                            accounts.log(peer.id, account, LogJob::Save { info, data });
                        }
                        None => {
                            logging.next += 1;
                            info.id = logging.next;
                            logging.kept.insert(info.id, Arc::new(data));
                            logging.saved.push(info);
                        }
                    }
                    "Log saved".to_string()
                }
            };
            tell(peer, Some(said));
        }
        LogAsk::Discard => {
            peer.logging.unsaved = None;
            tell(peer, None);
        }
        LogAsk::Delete { id } => {
            let logging = &mut peer.logging;
            if !logging.saved.iter().any(|log| log.id == id) {
                return;
            }
            logging.saved.retain(|log| log.id != id);
            logging.kept.remove(&id);
            if logging.open.as_ref().is_some_and(|(open, _)| *open == id) {
                logging.open = None;
            }
            if let Some((accounts, account)) = accounts {
                logging.waiting += 1;
                accounts.log(peer.id, account, LogJob::Delete(id));
            }
            tell(peer, Some("Log deleted".to_string()));
        }
        LogAsk::Piece { id, index } => {
            let logging = &mut peer.logging;
            if !logging.saved.iter().any(|log| log.id == id) {
                // (Deleted meanwhile, or never there: nothing to send.)
                send_piece(peer, id, index, &[]);
                return;
            }
            if let Some(data) = logging.kept.get(&id).cloned() {
                send_piece(peer, id, index, &data);
                return;
            }
            if let Some((_, data)) = logging.open.clone().filter(|(open, _)| *open == id) {
                send_piece(peer, id, index, &data);
                return;
            }
            if logging.asked.len() < MOST_ASKED {
                logging.asked.push_back((id, index));
            }
            if logging.loading != Some(id)
                && let Some((accounts, account)) = accounts
            {
                logging.loading = Some(id);
                accounts.log(peer.id, account, LogJob::Load(id));
            }
        }
        LogAsk::Upload {
            index,
            last,
            bytes,
            tune,
        } => upload(peer, index, last, bytes, tune),
    }
}

/// Piece `index` of a dyno run's log (recorded by the game, from its copy of the car on
/// the rollers): with the last, it's the log not saved yet, if it reads and the car
/// (as the server has it) can log.
fn upload(peer: &mut Peer, index: u32, last: bool, Blob(bytes): Blob, tune: Option<String>) {
    let logging = &mut peer.logging;
    if index == 0 {
        logging.upload.clear();
    }
    if logging.upload.len() + bytes.len() > MOST_BYTES
        || logging.upload.len() != index as usize * crate::logs::PIECE
    {
        logging.upload.clear();
        return;
    }
    logging.upload.extend_from_slice(&bytes);
    if !last {
        return;
    }
    let data = std::mem::take(&mut logging.upload);
    let made = match (
        peer.shadow.spec(),
        peer.shadow.latest(),
        Log::from_bytes(&data),
    ) {
        (_, _, None) => Err("The log couldn't be read"),
        (Some(spec), Some(car), Some(log)) if crate::logs::why_not(car).is_none() => {
            let info = LogInfo {
                dyno: true,
                ..info_of(spec, car, tune)
            };
            Ok(finished(info, &log))
        }
        _ => Err("A programmable ECU logs"),
    };
    match made {
        Ok(unsaved) => {
            peer.logging.stop();
            peer.logging.unsaved = Some(unsaved);
            tell(peer, None);
        }
        Err(why) => tell(peer, Some(why.to_string())),
    }
}

fn send_piece(peer: &mut Peer, id: i64, index: u32, data: &[u8]) {
    peer.tell(&ToClient::LogPiece {
        id,
        index,
        size: data.len() as u32,
        bytes: Blob(piece(data, index).to_vec()),
    });
}

/// After the player's car was driven a step (`stepped`): the recorder samples it; it
/// stops when the log is full, or when the player left the car (into a shop's room,
/// another car, none).
pub fn step(peer: &mut Peer, stepped: bool) {
    let Some((recorder, _, spec)) = &mut peer.logging.recording else {
        return;
    };
    let why = match (peer.shadow.spec(), peer.shadow.latest()) {
        (Some(now), Some(_)) if now != spec => Some("The car changed: the log stopped".into()),
        _ if peer.shadow.away() => Some("Out of the car: the log stopped".into()),
        (Some(_), Some(car)) => match stepped && !recorder.step(car) {
            true => Some(format!(
                "The log reached {} minutes and stopped",
                MOST_SECONDS / 60
            )),
            false => None,
        },
        _ => Some("No car: the log stopped".into()),
    };
    if let Some(why) = why {
        peer.logging.stop();
        tell(peer, Some(why));
    }
}

/// What the database did with players' logs: the lists after saves and deletes, and the
/// samples of logs being fetched (the pieces asked for sent).
pub fn answers(mut server: ResMut<Server>, mut peers: Query<&mut Peer>) {
    let Some(accounts) = server.accounts.as_mut() else {
        return;
    };
    for (player, reply) in accounts.logs() {
        // (Gone meanwhile: the database has done it all.)
        let Some(mut peer) = peers.iter_mut().find(|peer| peer.id == player) else {
            continue;
        };
        let logging = &mut peer.logging;
        match reply {
            LogReply::List(list) => {
                logging.waiting = logging.waiting.saturating_sub(1);
                if let Ok(list) = list {
                    logging.saved = list;
                }
                if logging.waiting == 0 {
                    tell(&mut peer, None);
                }
            }
            LogReply::Data { id, data } => {
                if logging.loading == Some(id) {
                    logging.loading = None;
                }
                let data = Arc::new(data.unwrap_or_default());
                logging.open = Some((id, data.clone()));
                let asked: Vec<(i64, u32)> = logging.asked.iter().copied().collect();
                logging.asked.retain(|&(asked, _)| asked != id);
                for (_, index) in asked.into_iter().filter(|&(asked, _)| asked == id) {
                    send_piece(&mut peer, id, index, &data);
                }
            }
        }
    }
}
