//! ECU logs on the server (see `crate::logs`): each player's recorder samples the server's
//! own copy of their car, so the log is the real one and nothing big comes up from the
//! game. One log not saved yet is held per player until it's saved, thrown away or a new
//! one starts.

use super::protocol::ToClient;
use super::server::Peer;
use crate::logs::{LogAsk, LogInfo, LogStatus, Recorder};
use crate::spec::CarSpec;

/// A player's logging: the recorder running (with the log's info so far and what the car
/// was built of when it started), the log not saved yet (its info and packed samples).
#[derive(Default)]
pub struct Logging {
    recording: Option<(Recorder, LogInfo, CarSpec)>,
    unsaved: Option<(LogInfo, Vec<u8>)>,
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
            said,
        }
    }

    /// Stops recording: the log so far is the one not saved yet.
    fn stop(&mut self) {
        let Some((recorder, mut info, _)) = self.recording.take() else {
            return;
        };
        let bytes = recorder.log.to_bytes();
        info.seconds = recorder.log.seconds();
        info.size = bytes.len() as u32;
        self.unsaved = Some((info, bytes));
    }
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

/// What a player asks of their logs.
pub fn ask(peer: &mut Peer, ask: LogAsk) {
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
    }
}

/// After the player's car was driven a step (`stepped`): the recorder samples it; it
/// stops when the log is full, or when the player left the car (into a shop's room,
/// another car, none).
pub fn step(peer: &mut Peer, stepped: bool) {
    let Some((recorder, _, spec)) = &mut peer.logging.recording else {
        return;
    };
    let why = match (peer.shadow.spec(), peer.shadow.latest()) {
        (Some(now), Some(_)) if now != spec => Some("The car changed: the log stopped"),
        _ if peer.shadow.away() => Some("Out of the car: the log stopped"),
        (Some(_), Some(car)) => match stepped && !recorder.step(car) {
            true => Some("The log reached 10 minutes and stopped"),
            false => None,
        },
        _ => Some("No car: the log stopped"),
    };
    if let Some(why) = why {
        peer.logging.stop();
        tell(peer, Some(why.to_string()));
    }
}
