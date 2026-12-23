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

// Con el Mac muy cargado: ¿se vuelve a abrir? Y si no, qué ha pasado. Lo que escribe «open» va al archivo que se le da a la app como salida de errores.
const VECES = Number(process.env.VECES || 8), TANDA = Number(process.env.TANDA || 40), { spawn } = require('child_process'), os = require('os'); const stamp = () => (Date.now() / 1000).toFixed(2);
const ps = () => spawnSync('bash', ['-c', "ps -axo pid,ppid,pgid,stat,etime,command | grep -E '[k]ill -0|[U]nified.app|bin/[o]pen|^ *[0-9]+ .*[ ]open ' | cut -c1-190"], { encoding: 'utf8' }).stdout.trim() || '(nada)';
const ls = () => soft('bash', '-c', 'lsappinfo list | grep -A6 -i "\\"unified\\"" | tr "\\n" " " | cut -c1-500') || '(LaunchServices no la tiene por abierta)', load = () => os.loadavg()[0].toFixed(1);
const syslog = (secs) => { const r = spawnSync('bash', ['-c', `log show --last ${secs}s --style compact --info --debug --predicate '(process == "open") OR ((process == "launchservicesd" OR process == "runningboardd" OR process == "launchd" OR process == "coreservicesd" OR process == "loginwindow") AND eventMessage CONTAINS[c] "unified")' | tail -n 400 | cut -c1-600`], { encoding: 'utf8', timeout: 90000, maxBuffer: 1 << 26 }); return r.stdout || String(r.error); };
(async () => {
  run('defaults', 'write', '-g', 'AppleKeyboardUIMode', '-int', '2'); run('rm', '-rf', OLD); run('cp', '-R', APP, OLD); log(`macOS ${run('sw_vers', '-productVersion')} · ${run('uname', '-m')} · ${os.cpus().length} núcleos · instalada: ${version()}`); fs.writeFileSync(`${HOME}/hola.txt`, 'hola\n'); let good = 0, done = 0;
  const hogs = []; const press_on = (n) => { for (let i = 0; i < n; i++) hogs.push(spawn('sh', ['-c', 'while :; do /bin/ls /usr/lib /System/Library > /dev/null; done'], { stdio: 'ignore', detached: true })); }, release = () => { for (const h of hogs.splice(0)) try { process.kill(-h.pid, 'SIGKILL'); } catch {} };
  const inform = async (name, at) => { log(`    al cerrarse:\n      ${at}\n    ahora:\n      ${ps()}\n      ${ls()}`); shot(`${name}-no-vuelve`); const f = `${R}/registro-${name}.txt`; fs.writeFileSync(f, syslog(60)); log(`    registro: ${fs.readFileSync(f, 'utf8').split('\n').length} líneas`); };
  // Actualizándose de verdad, con otra ventana detrás. Las primeras, mientras se instalan los programas de las IA; después, con el Mac a tope.
  for (let i = 1; i <= VECES; i++) try {
    if (i === Math.floor(VECES / 2) + 1) press_on(os.cpus().length * 3); for (const p of pids()) spawnSync('kill', ['-9', p]); await sleep(800); run('rm', '-rf', APP); run('cp', '-R', OLD, APP); run('open', '-a', 'TextEdit', `${HOME}/hola.txt`); await sleep(1500);
    const err = `/tmp/p/errores-${i}.txt`; fs.rmSync(err, { force: true }); run('open', '-a', APP, '--stderr', err, '--env', `UNIFIED_UPDATES=${GOOD}`); await until('ventana abierta', () => ui('count windows') !== '0', 60000); ui('set frontmost to true'); place(); await sleep(7000);
    const old = pids()[0]; await press(`c${i}`); let gone = 0, back = 0, at; const t = Date.now();
    while (Date.now() - t < 45000) { const p = pids(); if (!gone && !p.includes(old)) { gone = stamp(); at = `${ps()}\n      ${ls()}`; } if (p.some((x) => x !== old)) { back = stamp(); break; } await sleep(40); }
    done++; const said = fs.existsSync(err) ? fs.readFileSync(err, 'utf8').trim() : '(sin archivo)'; log(`${i}: ${back ? '✓ vuelve' : '✗ NO vuelve'} · versión ${version()} · carga ${load()} · se cierra ${gone || 'no'} · vuelve ${back || 'no'}${said ? `\n    dice: ${said.slice(0, 700)}` : ''}`); if (back) good++; else await inform(`act${i}`, at);
  } catch (e) { log(`${i}: ✗ ${e.message.slice(0, 300)}`); shot(`c${i}-error`); }
  log(`ACTUALIZÁNDOSE: vuelve ${good} de ${done}`);
  const WAIT = 'while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; ', ways = { 'como está': `${WAIT}open "$1"; echo "open: $?" >&2`, 'insistiendo': `${WAIT}for i in 1 2 3 4 5; do open "$1" && { echo "a la $i" >&2; break; }; sleep 1; done` };
  if (!hogs.length) press_on(os.cpus().length * 3);
  for (const [name, order] of Object.entries(ways)) { let fine = 0, times = []; const said = {}; let told = 0;
    for (let i = 0; i < TANDA; i++) try {
      if (!pids().length) { spawnSync('open', [APP]); await until('ventana abierta', () => ui('count windows') !== '0'); await sleep(1500); } const old = pids()[0], err = '/tmp/p/solo.txt'; const fd = fs.openSync(err, 'w'); let at = '';
      spawn('/bin/sh', ['-c', order, old, APP], { detached: true, stdio: ['ignore', 'ignore', fd] }).unref(); fs.closeSync(fd); await sleep(30); const t = Date.now(); run('kill', old);
      try { await until('vuelve', () => { const p = pids(); if (!at && !p.includes(old)) at = `${ps()}\n      ${ls()}`; return p.some((x) => x !== old); }, 15000); fine++; times.push(((Date.now() - t) / 1000).toFixed(1)); await until('ventana abierta', () => ui('count windows') !== '0'); await sleep(900); } catch { if (told++ < 2) await inform(`solo-${name.replace(/ /g, '-')}-${i}`, at); }
      const k = fs.readFileSync(err, 'utf8').trim().replace(/pid[= ]*\d+/gi, 'pid').replace(/0x[0-9a-f]+/gi, '0x…').slice(0, 500); said[k] = (said[k] ?? 0) + 1;
    } catch (e) { log(`   ${e.message.slice(0, 200)}`); }
    log(`SOLO ABRIR, ${name}: vuelve ${fine} de ${TANDA} · carga ${load()} · tarda ${times.join(' ')}`); for (const [k, n] of Object.entries(said)) log(`   ${n} veces: ${k}`); }
  release(); for (const p of pids()) spawnSync('kill', ['-9', p]); log('LISTO'); process.exit(0);
})();
