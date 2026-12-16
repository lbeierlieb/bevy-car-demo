// The AudioWorklet playing the game's sound off the main thread (`audio::web`): the
// game's own wasm module (compiled once by the page, handed over in the node's options),
// with no game started in it, mixing every voice a render quantum at a time. The game's
// messages come through the port (from `carSimAudio` in `index.html`); those before the
// module is ready wait.
import './audio-text.js';
import init, { audio_message, audio_render } from './car-sim.js';

// `mixer::QUANTUM`: the frames of a block, left then right.
const QUANTUM = 128;

class CarSimAudio extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.wasm = null;
    this.view = null;
    this.early = [];
    this.port.onmessage = (event) => {
      if (this.wasm) audio_message(event.data);
      else if (this.early) this.early.push(event.data);
    };
    init({ module_or_path: options.processorOptions.module }).then(
      (wasm) => {
        for (const message of this.early) audio_message(message);
        this.early = null;
        this.wasm = wasm;
      },
      (e) => {
        this.early = null;
        console.error('The sound could not start:', e);
      },
    );
  }

  process(inputs, outputs) {
    const out = outputs[0];
    if (!this.wasm || out.length < 2) return true;
    // (The mixer's block is a quantum of 128 frames, what every browser renders.)
    const frames = Math.min(out[0].length, QUANTUM);
    const at = audio_render(frames) / 4;
    // A new view whenever the module's memory grew (the old one is detached).
    if (!this.view || this.view.buffer !== this.wasm.memory.buffer) {
      this.view = new Float32Array(this.wasm.memory.buffer);
    }
    out[0].set(this.view.subarray(at, at + frames));
    out[1].set(this.view.subarray(at + QUANTUM, at + QUANTUM + frames));
    return true;
  }
}

registerProcessor('car-sim', CarSimAudio);
