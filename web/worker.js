// The Worker that builds the map's chunk meshes off the main thread (`scenery::worker`):
// the game's own wasm module (compiled once by the page and handed over first), with no
// game started in it. Every other message is the main thread's (a buffer), taken in at
// once; the work is done one piece at a time, each a task of its own, so newer messages
// get in between (and can drop older work).
import init, { worker_message, worker_work } from './car-sim.js';

let ready = false;
const early = [];
const next = new MessageChannel();
let scheduled = false;

function kick() {
  if (!scheduled) {
    scheduled = true;
    next.port2.postMessage(0);
  }
}

next.port1.onmessage = () => {
  scheduled = false;
  if (worker_work()) kick();
};

function take(buffer) {
  worker_message(new Uint8Array(buffer));
  kick();
}

self.onmessage = (event) => {
  if (event.data && event.data.module) {
    init({ module_or_path: event.data.module }).then(() => {
      console.log('The Worker is ready');
      ready = true;
      for (const buffer of early) take(buffer);
      early.length = 0;
    }, (e) => console.error('The Worker could not start:', e));
    return;
  }
  if (ready) take(event.data);
  else early.push(event.data);
};
