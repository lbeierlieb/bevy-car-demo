// The AudioWorklet's scope has no TextDecoder or TextEncoder, which the game's glue
// (`car-sim.js`) makes as it loads: plain UTF-8 ones, made before it (imported first by
// `audio.js`). The mixer passes no strings; only an error's message would.
if (typeof globalThis.TextDecoder === 'undefined') {
  globalThis.TextDecoder = class {
    decode(bytes) {
      if (!bytes || bytes.length === 0) return '';
      let escaped = '';
      for (const byte of bytes) escaped += '%' + byte.toString(16).padStart(2, '0');
      try {
        return decodeURIComponent(escaped);
      } catch {
        return String.fromCharCode(...bytes);
      }
    }
  };
}
if (typeof globalThis.TextEncoder === 'undefined') {
  globalThis.TextEncoder = class {
    encode(text = '') {
      return Uint8Array.from(unescape(encodeURIComponent(text)), (c) => c.charCodeAt(0));
    }
    encodeInto(text, view) {
      const bytes = this.encode(text);
      view.set(bytes.subarray(0, view.length));
      return { read: text.length, written: Math.min(bytes.length, view.length) };
    }
  };
}
