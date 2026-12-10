// JS <-> Rust messaging.
//   JS -> Rust: window.ipc.postMessage(JSON) via send(cmd, payload)
//   Rust -> JS: window.FN.receive({ type, ... }), dispatched to handlers registered with on()

const handlers = new Map();

export function send(cmd, extra = {}) {
  try {
    window.ipc.postMessage(JSON.stringify({ cmd, ...extra }));
  } catch (err) {
    console.warn('ipc unavailable', cmd, err);
  }
}

export function on(type, fn) {
  handlers.set(type, fn);
}

window.FN = {
  receive(msg) {
    const fn = msg && handlers.get(msg.type);
    if (fn) fn(msg);
  },
};

// Surface UI errors in the app's stderr (handy when debugging the web view).
window.addEventListener('error', (e) => send('log', { message: `${e.message} @ ${e.filename}:${e.lineno}` }));
window.addEventListener('unhandledrejection', (e) => send('log', { message: `unhandled: ${e.reason}` }));
