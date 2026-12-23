// Instala los seis programas con las mismas órdenes que enseña Unified, una detrás de otra, como haría cualquiera. Uso: programas.js <carpeta de resultados>
const { spawn, spawnSync } = require('child_process'); const fs = require('fs'), path = require('path');
const R = process.argv[2], windows = process.platform === 'win32', t0 = Date.now(); let bad = 0;
(async () => {
  const text = path.join(R, '..', 'text.mjs'); fs.copyFileSync(path.join(__dirname, 'text.js'), text);
  Object.defineProperty(globalThis, 'navigator', { value: { userAgent: windows ? 'Windows NT 10.0' : 'Macintosh' }, configurable: true });
  const { SETUP } = await import(require('url').pathToFileURL(text)); fs.rmSync(text);
  if (process.env.A_LA_VEZ) await Promise.all(Object.entries(SETUP).map(([agent, { install }]) => new Promise((done) => {
    const t = Date.now(), log = fs.openSync(path.join(R, `programa-${agent}.txt`), 'w'); const child = spawn('bash', ['-c', install], { stdio: ['ignore', log, log], env: { ...process.env, CODEX_NON_INTERACTIVE: '1' } });
    child.on('close', (code) => { if (code) bad++; console.log(`${agent}: código ${code}, ${((Date.now() - t) / 1000).toFixed(0)} s`); done(); });
  })));
  else for (const [agent, { install }] of Object.entries(SETUP)) {
    const t = Date.now(), log = fs.openSync(path.join(R, `programa-${agent}.txt`), 'w'); fs.writeSync(log, `${install}\n\n`);
    // En Windows, con PowerShell como viene de serie en cualquier ordenador: sin permiso para ejecutar guiones. Aquí GitHub lo tiene abierto.
    const [program, args] = windows ? ['powershell.exe', ['-NoProfile', '-NonInteractive', '-OutputFormat', 'Text', '-ExecutionPolicy', 'Restricted', '-EncodedCommand', Buffer.from(`$ProgressPreference='SilentlyContinue'; ${install}; exit $LASTEXITCODE`, 'utf16le').toString('base64')]] : ['bash', ['-c', install]];
    const r = spawnSync(program, args, { stdio: ['ignore', log, log], timeout: 240000, env: { ...process.env, CODEX_NON_INTERACTIVE: '1' } }); fs.closeSync(log);
    if (r.status) bad++; console.log(`${agent}: código ${r.status}${r.error ? ` ${r.error.message}` : ''}, ${((Date.now() - t) / 1000).toFixed(0)} s`);
  }
  if (!windows) for (const name of ['claude', 'codex', 'agy', 'grok', 'kimi', 'vibe-acp']) {
    const file = ['.local/bin', '.grok/bin', '.kimi-code/bin'].map((d) => path.join(process.env.HOME, d, name)).find((f) => fs.existsSync(f)) ?? name;
    const times = [0, 1].map(() => { const t = Date.now(), r = spawnSync(file, ['--version'], { timeout: 60000, encoding: 'utf8' }); return `${(r.stdout ?? String(r.error)).trim().split('\n')[0]} en ${Date.now() - t} ms`; });
    console.log(`${name}: ${times.join(', y luego ')} (${file})`);
  }
  console.log(`${bad} con código distinto de cero, ${((Date.now() - t0) / 1000).toFixed(0)} s en total`);
})();
