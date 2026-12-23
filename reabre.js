// Con la 0.3.99 en Aplicaciones: sale el aviso, rechaza lo que no va firmado, se actualiza a la 0.4.0 y se vuelve a abrir sola.
// Uso: actualiza-mac.js <dirección de la versión buena> <dirección de la tocada>. La página no se puede leer desde fuera en estos Mac: se maneja con el teclado y se mira en las fotos.
const { spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path'), crypto = require('crypto');
const [GOOD, BAD] = process.argv.slice(2), VIEJA = '0.3.99', NUEVA = '0.4.0', R = process.env.RESULTADOS, HOME = process.env.HOME, APP = '/Applications/Unified.app', OLD = '/tmp/p/vieja.app', UPDATED = '/tmp/p/nueva.app'; const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now(), log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`); let bad = 0; const ok = (c, m) => { log(`${c ? '✓' : '✗'} ${m}`); if (!c) bad++; };
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: 'utf8', timeout: 25000, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }).trim(), soft = (...a) => { try { return run(...a); } catch (e) { return `(${e.message.split('\n')[0].slice(0, 160)})`; } };
const tell = (...lines) => run('osascript', ...['tell application "System Events" to tell (first process whose bundle identifier is "dev.unified.desktop")', ...lines, 'end tell'].flatMap((l) => ['-e', l]));
// A veces System Events tarda en ver la ventana, sobre todo en los Mac con Intel de GitHub.
const ui = (...lines) => { for (let i = 0; ; i++) try { return tell(...lines); } catch (e) { if (i > 11 || !/-1719/.test(e.message)) throw e; spawnSync('sleep', ['0.5']); } };
// La misma ventana en todos: las pantallas de GitHub no son iguales, y se pulsa por su sitio.
const place = () => { ui('set position of window 1 to {0, 31}', 'set size of window 1 to {1024, 677}'); return ui('get size of window 1'); };
const shot = (name) => soft('screencapture', '-x', `${R}/${name}.png`), hash = () => { const f = '/tmp/p/ahora.png'; soft('screencapture', '-x', f); const h = crypto.createHash('sha1').update(fs.readFileSync(f)).digest('hex'); fs.rmSync(f); return h; };
const pids = () => spawnSync('pgrep', ['-x', 'unified'], { encoding: 'utf8' }).stdout.trim().split('\n').filter(Boolean), version = () => soft('plutil', '-extract', 'CFBundleShortVersionString', 'raw', `${APP}/Contents/Info.plist`);
// Los iconos de Unified en el Dock: «true» si está abierta. Si el Dock de ese Mac está parado no sale ninguno, y no se puede mirar.
const dock = () => soft('osascript', '-e', 'tell application "System Events" to tell process "Dock" to get value of attribute "AXIsApplicationRunning" of (every UI element of list 1 whose name is "Unified")').split(', ').filter(Boolean);
const until = async (what, test, ms = 30000) => { const end = Date.now() + ms; let last; while (Date.now() < end) { try { const v = await test(); if (v) return v; } catch (e) { last = e.message.slice(0, 200); } await sleep(150); } throw new Error(`no llega a: ${what} ${last ?? ''}`); };
const launch = async (updates) => { run('open', '-a', APP, '--env', `UNIFIED_UPDATES=${updates}`); await until('ventana abierta', () => ui('count windows') !== '0'); ui('set frontmost to true'); place(); await sleep(4500); };
const quit = async () => { ui('set frontmost to true', 'keystroke "q" using command down'); await until('se cierra con ⌘Q', () => !pids().length, 8000); await sleep(800); };
// Cerrar, las novedades, «Ahora no» y «Actualizar»: el cuarto. En el fallo, «Cerrar» y «Probar otra vez».
const press = async (photo) => {
  const before = hash(); for (let i = 0; i < 4; i++) { ui('key code 48'); await sleep(120); } await sleep(200); shot(`${photo}-foco`); const focused = hash(); ui('key code 49'); await sleep(700);
  if (hash() !== focused && focused !== before) return log('   pulsado con el teclado');
  const [x, y] = ui('get position of window 1').split(', ').map(Number), [w, h] = ui('get size of window 1').split(', ').map(Number); log(`   con el teclado no; con el ratón, en la ventana de ${w}x${h}`);
  for (const dy of [218, 206, 230, 194, 242]) { const was = hash(), at = [x + w / 2 + 163, y + h / 2 + dy]; run('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); const p = $.CGPointMake(${at}); for (const type of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) { $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, type, p, $.kCGMouseButtonLeft)); delay(0.1); }`); await sleep(700); if (hash() !== was) return log(`   pulsado en ${at}`); }
  throw new Error('no acierto con «Actualizar»');
};
const bin = `${HOME}/ia-de-mentira`, dir = `${HOME}/Proyectos/Tienda de prueba`, data = `${HOME}/.unified`; for (const d of [bin, dir, data]) fs.mkdirSync(d, { recursive: true });
for (const name of ['claude', 'codex']) { fs.copyFileSync(path.join(__dirname, 'ia-de-prueba.sh'), `${bin}/${name}`); fs.chmodSync(`${bin}/${name}`, 0o755); }
fs.writeFileSync(`${dir}/hola.txt`, 'hola\n'); for (const a of [['init', '-q', '-b', 'main', '.'], ['add', '-A'], ['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'inicial']]) execFileSync('git', a, { cwd: dir });
fs.writeFileSync(`${data}/ajustes.json`, JSON.stringify({ last_project: dir, confirm_plan: false, claude: { program: `${bin}/claude` }, gpt: { program: `${bin}/codex` } }));
const jobs = () => { try { return fs.readdirSync(`${data}/encargos`).map((id) => JSON.parse(fs.readFileSync(`${data}/encargos/${id}/encargo.json`, 'utf8'))); } catch { return []; } }, status = () => { const i = jobs().at(-1); const j = i?.info ?? i; return j ? `${j.claude.status} ${j.gpt.status}` : ''; };

// ¿Por qué no se vuelve a abrir en los Mac con Intel? Primero, actualizaciones de verdad apuntando qué contesta macOS a la orden de abrirla; después, solo cerrar y abrir, de varias maneras.
const VECES = Number(process.env.VECES || 5), TANDA = Number(process.env.TANDA || 10), BIN = '/tmp/p/bin', APUNTES = '/tmp/p/open.txt';
fs.mkdirSync(BIN, { recursive: true }); fs.writeFileSync(`${BIN}/open`, `#!/bin/bash\nout=$(/usr/bin/open "$@" 2>&1); r=$?\necho "$(perl -MTime::HiRes=time -e 'printf "%.2f", time') open $* → $r · $out" >> ${APUNTES}\nexit $r\n`); fs.chmodSync(`${BIN}/open`, 0o755);
const stamp = () => (Date.now() / 1000).toFixed(2), notes = () => { try { return fs.readFileSync(APUNTES, 'utf8').trim(); } catch { return '(a «open» no lo ha llamado nadie)'; } };
const ps = () => spawnSync('bash', ['-c', "ps -axo pid,ppid,pgid,stat,etime,command | grep -E '[k]ill -0|[U]nified.app|bin/[o]pen' | cut -c1-170"], { encoding: 'utf8' }).stdout.trim() || '(nada)';
const ls = () => soft('bash', '-c', 'lsappinfo list | grep -A6 -i "\\"unified\\"" | tr "\\n" " " | cut -c1-400') || '(LaunchServices no la tiene por abierta)';
const syslog = (secs) => soft('bash', '-c', `log show --last ${secs}s --style compact --info --predicate '(process == "open" OR process == "launchservicesd" OR process == "runningboardd" OR process == "launchd" OR process == "coreservicesd") AND (eventMessage CONTAINS[c] "unified" OR process == "open")' | tail -n 60 | cut -c1-400`);
(async () => {
  run('defaults', 'write', '-g', 'AppleKeyboardUIMode', '-int', '2'); run('rm', '-rf', OLD); run('cp', '-R', APP, OLD); log(`macOS ${run('sw_vers', '-productVersion')} · ${run('uname', '-m')} · instalada: ${version()}`); let good = 0;
  for (let i = 1; i <= VECES; i++) try {
    for (const p of pids()) spawnSync('kill', ['-9', p]); await sleep(800); run('rm', '-rf', APP); run('cp', '-R', OLD, APP); fs.rmSync(APUNTES, { force: true });
    run('/usr/bin/open', '-a', APP, '--env', `UNIFIED_UPDATES=${GOOD}`, '--env', `PATH=${BIN}:/usr/bin:/bin:/usr/sbin:/sbin`); await until('ventana abierta', () => ui('count windows') !== '0'); ui('set frontmost to true'); place(); await sleep(4500);
    const old = pids()[0]; await press(`r${i}`); let gone = 0, back = 0, at; const t = Date.now();
    while (Date.now() - t < 30000) { const p = pids(); if (!gone && !p.includes(old)) { gone = stamp(); at = `${ps()}\n      ${ls()}`; } if (p.some((x) => x !== old)) { back = stamp(); break; } await sleep(60); }
    log(`${i}: ${back ? '✓ vuelve' : '✗ NO vuelve'} · versión ${version()} · se cierra ${gone || 'no'} · vuelve ${back || 'no'}\n    ${notes().replace(/\n/g, '\n    ')}`); if (back) good++;
    else { log(`    al cerrarse:\n      ${at}\n    ahora:\n      ${ps()}\n      ${ls()}`); shot(`r${i}-no-vuelve`); const f = `${R}/registro-${i}.txt`; fs.writeFileSync(f, syslog(50)); log(`    registro: ${fs.readFileSync(f, 'utf8').split('\n').length} líneas (${path.basename(f)})`); }
  } catch (e) { log(`${i}: ✗ ${e.message.slice(0, 300)}`); shot(`r${i}-error`); }
  log(`ACTUALIZÁNDOSE: vuelve ${good} de ${VECES}`);
  // Solo cerrar y volver a abrir, sin actualizar. SIGTERM la cierra igual que al actualizarse.
  const WAIT = 'while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; ', ways = { 'como está': `${WAIT}open "$1"`, 'insistiendo': `${WAIT}for i in 1 2 3 4 5; do open "$1" && break; sleep 1; done`, 'con -n': `${WAIT}open -n "$1"` };
  for (const [name, order] of Object.entries(ways)) { let fine = 0; const times = [], said = {};
    for (let i = 0; i < TANDA; i++) try {
      if (!pids().length) { run('/usr/bin/open', APP); await until('ventana abierta', () => ui('count windows') !== '0'); await sleep(1200); } fs.rmSync(APUNTES, { force: true }); const old = pids()[0];
      const { spawn } = require('child_process'); spawn('/bin/sh', ['-c', order, old, APP], { detached: true, stdio: 'ignore', env: { ...process.env, PATH: `${BIN}:/usr/bin:/bin` } }).unref(); await sleep(30); const t = Date.now(); run('kill', old);
      try { await until('vuelve', () => pids().some((p) => p !== old), 12000); fine++; times.push(((Date.now() - t) / 1000).toFixed(1)); await until('ventana abierta', () => ui('count windows') !== '0'); await sleep(1200); } catch { await sleep(200); } 
      for (const l of notes().split('\n')) { const k = l.replace(/^[\d.]+ /, '').replace(/pid[= ]*\d+/gi, 'pid').slice(0, 260); said[k] = (said[k] ?? 0) + 1; }
    } catch (e) { log(`   ${e.message.slice(0, 200)}`); }
    log(`SOLO ABRIR, ${name}: vuelve ${fine} de ${TANDA} · tarda ${times.join(' ')}`); for (const [k, n] of Object.entries(said)) log(`   ${n} veces: ${k}`); }
  for (const p of pids()) spawnSync('kill', ['-9', p]); process.exit(0);
})();
