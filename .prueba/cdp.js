// Maneja la ventana de Unified en Windows por el puerto de depuración de WebView2.
const { spawn } = require('child_process'); const fs = require('fs');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
exports.sleep = sleep;
exports.connect = async (ports, shots) => {
  let page;
  for (const end = Date.now() + 40000; Date.now() < end && !page; ) {
    for (const port of ports) try { page ??= (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page' && !t.url.startsWith('about:')); } catch {}
    if (!page) await sleep(100);
  }
  if (!page) throw new Error('la ventana no aparece');
  const ws = new WebSocket(page.webSocketDebuggerUrl); const waiting = new Map(); let id = 0;
  await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
  ws.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); } };
  const send = (method, params = {}) => new Promise((ok, no) => {
    const n = ++id; const late = setTimeout(() => no(new Error(`${method}: sin respuesta`)), 20000);
    waiting.set(n, (m) => { clearTimeout(late); m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result); });
    ws.send(JSON.stringify({ id: n, method, params }));
  });
  const run = async (script, ...args) => {
    const r = await send('Runtime.evaluate', { expression: `(function () { ${script} }).apply(null, ${JSON.stringify(args)})`, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const FIND = `const el = [...document.querySelectorAll(arguments[0])].find((e) => !arguments[1] || e.textContent.trim().includes(arguments[1]));`;
  const find = async (css, text = null) => {
    for (let i = 0; i < 300; i++) { if (await run(`${FIND} return !!el`, css, text)) return; await sleep(50); }
    throw new Error(`no aparece ${css} ${text ?? ''}`);
  };
  return {
    run, find, send,
    click: async (css, text = null) => {
      await find(css, text);
      const { x, y } = await run(`${FIND} el.scrollIntoView({ block: 'nearest' }); const r = el.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }`, css, text);
      for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    },
    type: async (css, text) => { await find(css); await run(`document.querySelector(arguments[0]).focus()`, css); await send('Input.insertText', { text }); },
    until: async (script, what, ms = 30000) => { const end = Date.now() + ms; while (Date.now() < end) { const v = await run(script); if (v) return v; await sleep(60); } throw new Error(`no llega a: ${what}`); },
    shot: async (name) => fs.writeFileSync(`${shots}/${name}.png`, Buffer.from((await send('Page.captureScreenshot')).data, 'base64')),
    leave: () => ws.close(),
  };
};
