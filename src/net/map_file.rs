//! Switching the game onto the server's map, which it streams (`map_stream`): the game
//! starts on an empty placeholder (`Terrain::empty`) and has no map of its own; joining,
//! the server says which it has (`ToClient::MapIs`), the game reads its layer
//! (`Loaded::streamed`), switches the world to it (`switch`) and says hello again on it,
//! which lets it in. Also how far that is (`Progress`, for the joining screen) and work
//! done off the main thread (`Task`).

use bevy::prelude::*;

use crate::terrain::{Spawn, Terrain};
use crate::traffic::network::Network;

/// How far getting onto the server's map is, for the joining screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Fetching its layer.
    Finding,
    /// Reading it.
    Loading,
    /// On it, our car waits for the ground round it: `here` of the `wanted` groups are
    /// here (`map_stream`).
    Ground { here: u32, wanted: u32 },
}

/// The server's map, read: a streamed map from its layer, no group here yet.
pub struct Loaded {
    terrain: Terrain,
}

impl Loaded {
    /// The map's fingerprint.
    pub(super) fn fingerprint(&self) -> u64 {
        self.terrain.fingerprint
    }

    /// A streamed map from its layer's file (`Terrain::from_layer`): what a join switches
    /// to (`switch`) before its groups come (`net::map_stream`).
    pub(crate) fn streamed(layer: &[u8]) -> Result<Self, String> {
        let terrain = Terrain::from_layer(layer)
            .map_err(|e| format!("The server's map couldn't be read: {e}"))?;
        Ok(Self { terrain })
    }
}

/// Puts the world on a map read while joining (before there's a car): the map (no road
/// network: a streamed map's traffic lights are its layer's,
/// `traffic::lights::Signalling`), the scenery and the map view built anew, the camera's
/// start on it. Our car (on the map before) goes: the server gives one on this.
pub(super) fn switch(world: &mut World, loaded: Loaded) {
    let Loaded { terrain } = loaded;
    info!("On the server's map {:016x} now", terrain.fingerprint);
    world.insert_resource(Spawn::for_map(&terrain));
    world.insert_resource(terrain);
    world.remove_resource::<Network>();
    if world.contains_resource::<Messages<crate::scenery::Reload>>() {
        world.write_message(crate::scenery::Reload);
    }
    if let Some(mut view) = world.get_resource_mut::<crate::map::MapView>() {
        view.forget_map();
    }
    let cars: Vec<Entity> = (world.query_filtered::<Entity, With<crate::car::Car>>())
        .iter(world)
        .collect();
    for car in cars {
        world.despawn(car);
    }
    if let Some(mut prediction) = world.get_resource_mut::<super::predict::Prediction>() {
        prediction.forget();
    }
}

/// Work done off the main thread (natively a thread of its own; on the web, which has
/// none, the next time it's looked at, or a JavaScript promise), looked at each frame.
pub struct Task<T>(platform::TaskInner<T>);

#[cfg(not(target_arch = "wasm32"))]
use native as platform;
#[cfg(target_arch = "wasm32")]
use web as platform;

/// Natively: work on threads of its own.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::Task;

    pub enum TaskInner<T> {
        Thread(Option<std::thread::JoinHandle<T>>),
        Done(Option<Box<T>>),
    }

    impl<T: Send + 'static> Task<T> {
        pub(in crate::net) fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
            let thread = std::thread::Builder::new()
                .name("map".into())
                .spawn(work)
                .expect("couldn't start a thread");
            Self(TaskInner::Thread(Some(thread)))
        }

        /// Done already, with `value`.
        pub(in crate::net) fn done(value: T) -> Self {
            Self(TaskInner::Done(Some(Box::new(value))))
        }

        /// What it came to, once done (an error if it failed).
        pub(in crate::net) fn poll(&mut self) -> Option<Result<T, String>> {
            match &mut self.0 {
                TaskInner::Done(value) => value.take().map(|value| Ok(*value)),
                TaskInner::Thread(thread) => {
                    if !thread.as_ref()?.is_finished() {
                        return None;
                    }
                    let done = thread.take()?.join();
                    Some(done.map_err(|_| "The server's map couldn't be read".to_string()))
                }
            }
        }
    }
}

/// On the web: work done the frame after, or a JavaScript promise.
#[cfg(target_arch = "wasm32")]
mod web {
    use super::Task;

    pub type TaskInner<T> = std::sync::Arc<std::sync::Mutex<WebTask<T>>>;

    pub enum WebTask<T> {
        Later(Box<dyn FnOnce() -> T + Send>),
        Waiting,
        Done(T),
        Taken,
    }

    impl<T: Send + 'static> Task<T> {
        /// Done the next time it's looked at (the frame after, so the screen can say what's
        /// going on while it holds the page up).
        pub(in crate::net) fn spawn(work: impl FnOnce() -> T + Send + 'static) -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(WebTask::Later(
                Box::new(work),
            ))))
        }

        /// Done already, with `value`.
        pub(in crate::net) fn done(value: T) -> Self {
            Self(std::sync::Arc::new(std::sync::Mutex::new(WebTask::Done(
                value,
            ))))
        }

        pub(in crate::net) fn from_future(
            future: impl std::future::Future<Output = T> + 'static,
        ) -> Self {
            let task = std::sync::Arc::new(std::sync::Mutex::new(WebTask::Waiting));
            let done = task.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let result = future.await;
                *done.lock().unwrap() = WebTask::Done(result);
            });
            Self(task)
        }

        pub(in crate::net) fn poll(&mut self) -> Option<Result<T, String>> {
            let mut task = self.0.lock().unwrap();
            match std::mem::replace(&mut *task, WebTask::Taken) {
                WebTask::Later(work) => Some(Ok(work())),
                WebTask::Done(result) => Some(Ok(result)),
                waiting => {
                    *task = waiting;
                    None
                }
            }
        }
    }
}
