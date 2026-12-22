// En el Safari de verdad: ¿cuenta el hueco de abajo cuando lo que hay casi cabe? Con el estilo de antes y con el de ahora.
const { spawn } = require('child_process'); const fs = require('fs'), path = require('path');
const css = fs.readFileSync(path.join(__dirname, '..', 'ui', 'app.css'), 'utf8'); const antes = `${css}\n.flow { padding-bottom: 26px !important } .flow::after { display: none !important }`;
const call = async (method, url, body) => { const r = await fetch(`http://127.0.0.1:4999${url}`, { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) }); const { value } = await r.json(); if (value?.error) throw new Error(`${value.error}: ${value.message}`); return value; };
(async () => {
  const driver = spawn('safaridriver', ['-p', '4999'], { stdio: 'ignore' }); await new Promise((r) => setTimeout(r, 2500));
  const { sessionId, capabilities } = await call('POST', '/session', { capabilities: { alwaysMatch: { browserName: 'safari' } } }); console.log(`Safari ${capabilities.browserVersion}`);
  const at = `/session/${sessionId}`; await call('POST', `${at}/url`, { url: 'about:blank' });
  for (const [name, style] of [['antes', antes], ['ahora', css]]) for (const barra of [false, true]) {
    const r = await call('POST', `${at}/execute/sync`, { args: [style, barra], script: `
      document.documentElement.innerHTML = '<head><style></style></head><body></body>'; document.querySelector('style').textContent = arguments[0] + (arguments[1] ? '.flow::-webkit-scrollbar{width:15px}' : '');
      return [360, 370, 380, 390, 400, 420].map((alto) => {
        const box = document.createElement('div'); box.className = 'flow'; box.style.cssText = 'height:400px;flex:none;box-sizing:border-box;position:fixed;left:0;top:0;width:300px';
        const b = document.createElement('div'); b.className = 'block'; b.style.height = alto + 'px'; box.append(b); document.body.append(box); box.scrollTop = 9999;
        const r = (box.scrollHeight === Math.max(400, 32 + alto) ? 'bien' : 'MAL') + ' ' + box.scrollHeight + '/' + Math.max(400, 32 + alto) + ' baja ' + box.scrollTop; box.remove(); return r; }).join(' | ')` });
    console.log(`${name}${barra ? ' con barra fija' : ''}: ${r}`);
  }
  await call('DELETE', at); driver.kill(); process.exit(0);
})().catch((e) => { console.log(String(e)); process.exit(1); });
