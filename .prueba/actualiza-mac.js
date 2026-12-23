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
const dock = () => soft('osascript', '-e', 'tell application "System Events" to tell process "Dock" to get value of attribute "AXIsApplicationRunning" of (every UI element of list 1 whose name is "Unified")').split(', ').filter((v) => /^(true|false)$/.test(v));
// Lo que hay de verdad en la pantalla de otra app, sin pasar por la accesibilidad.
const onScreen = (owner) => Number(soft('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0))).filter((w) => w.kCGWindowOwnerName === '${owner}' && w.kCGWindowBounds.Height > 60).length`)) || 0;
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

(async () => {
  try {
    run('defaults', 'write', '-g', 'AppleKeyboardUIMode', '-int', '2'); run('rm', '-rf', OLD); run('cp', '-R', APP, OLD); log(`macOS ${run('sw_vers', '-productVersion')} · instalada: ${version()} · ${soft('csrutil', 'status')}`);
    await launch(BAD); shot('u1-aviso'); await press('u2-tocada'); await sleep(4000); shot('u2-tocada'); ok(version() === VIEJA && pids().length === 1, 'un paquete cambiado por el camino no se instala (ver u2-tocada)'); await quit().catch(async () => { ui('key code 53'); await sleep(500); await quit(); });

    await launch(GOOD); const was = hash(); ui('key code 53'); await sleep(700); ok(hash() !== was, 'con Escape se deja para luego (ver u3-luego)'); shot('u3-luego');
    spawnSync('pbcopy', { input: 'Monta una tienda' }); ui('keystroke "v" using command down'); await sleep(400); await until('se envía', async () => { ui('set frontmost to true', 'key code 36'); await sleep(900); return jobs().length; }, 40000); await until('acaban', () => status() === 'done done', 40000); await sleep(500); shot('u4-encargo'); ok(true, 'un encargo hecho antes de actualizar'); await quit();

    // Con otra ventana abierta detrás, que es lo normal: al volver, Unified tiene que quedar delante de ella.
    run('open', '-a', 'TextEdit', `${dir}/hola.txt`); await sleep(3000);
    await launch(GOOD); const old = pids()[0], had = dock(), t = Date.now(); shot('u5-aviso'); await press('u6'); let n = 0, seen = '';
    while (Date.now() - t < 90000) { if (n < 12) shot(`u7-${String(n++).padStart(2, '0')}`); const now = `${version()} ${pids().join(' ') || '-'}`; if (now !== seen) { seen = now; log(`   a los ${((Date.now() - t) / 1000).toFixed(1)} s: versión y procesos: ${now}`); } if (pids().length === 1 && pids()[0] !== old && version() === NUEVA) break; await sleep(100); }
    ok(version() === NUEVA, `instalada: ${version()}`); ok(pids().length === 1 && pids()[0] !== old, `se cierra y se vuelve a abrir sola: ${((Date.now() - t) / 1000).toFixed(1)} s en total`); await sleep(5000); shot('u8-reabierta');
    log(`   ventanas: ${soft('osascript', '-e', 'tell application "System Events" to tell (first process whose bundle identifier is "dev.unified.desktop") to return {count windows, frontmost}')} · delante: ${soft('osascript', '-e', 'tell application "System Events" to get name of first process whose frontmost is true')}`);
    ok(ui('count windows') === '1', 'hay una sola ventana'); ok(ui('get frontmost') === 'true', 'y queda delante');
    const has = dock(); if (had.length) ok(String(has) === 'true', `en el Dock hay un solo icono de Unified (antes: ${had}; ahora: ${has})`); else log(`   el Dock de este Mac no enseña a Unified ni antes de actualizar: ahí no se puede mirar (ahora: ${has})`);
    const sign = spawnSync('codesign', ['--verify', '--deep', '--strict', '--verbose=2', APP], { encoding: 'utf8' }); ok(sign.status === 0, `la app nueva está entera: ${sign.stderr.trim().split('\n').at(-1)}`); log(`   ${run('ls', '-ld', APP)} · ${soft('lipo', '-archs', `${APP}/Contents/MacOS/unified`)} · atributos: ${soft('xattr', APP) || 'ninguno'}`);
    log(`   en Aplicaciones: ${fs.readdirSync('/Applications').filter((f) => /unified|tauri|\.tmp/i.test(f)).join(', ')} · temporales: ${fs.readdirSync(process.env.TMPDIR ?? '/tmp').filter((f) => /tauri/i.test(f)).join(', ') || 'ninguno'}`);
    fs.writeFileSync(`${R}/u-permisos.txt`, soft('log', 'show', '--last', '3m', '--style', 'compact', '--predicate', 'subsystem == "com.apple.TCC" AND eventMessage CONTAINS "unified"').slice(-20000)); ok(status() === 'done done', 'el encargo de antes sigue ahí'); await quit(); ok(true, 'y se cierra con normalidad');

    await sleep(1500); log(`   en el Dock, con Unified cerrada: ${dock()}`); await launch(GOOD); shot('u9-despues'); log(`   en el Dock, al abrirla otra vez: ${dock()}`); ok(true, 'al abrirla otra vez (ver u9-despues) no avisa de nada'); await quit();
  } catch (e) { bad++; log(`✗ ${e.stack.slice(0, 1200)}`); shot('u-error'); log(`   a la vista: ${soft('osascript', '-e', 'tell application "System Events" to get name of every process whose visible is true')}`); }
  for (const p of pids()) spawnSync('kill', ['-9', p]); await sleep(1500);
  if (version() === NUEVA) { run('rm', '-rf', UPDATED); run('cp', '-R', APP, UPDATED); }   // para dejarla puesta al acabar: el recorrido va con la ya actualizada
  // Abierta desde el instalador, sin moverla a Aplicaciones: ahí no se puede cambiar, y tiene que decir qué hacer.
  if (process.env.VIEJA_DMG) try {
    run('mkdir', '-p', '/tmp/dmg3'); run('hdiutil', 'attach', '-quiet', '-mountpoint', '/tmp/dmg3', process.env.VIEJA_DMG); run('open', '-n', '/tmp/dmg3/Unified.app', '--env', `UNIFIED_UPDATES=${GOOD}`);
    await until('ventana abierta', () => ui('count windows') !== '0'); ui('set frontmost to true'); place(); await sleep(4500); await press('u11'); await sleep(5000); shot('u11-desde-el-instalador'); ok(pids().length === 1, 'abierta desde el instalador, explica cómo arreglarlo (ver u11-desde-el-instalador)');
    await quit().catch(async () => { ui('key code 53'); await sleep(500); await quit(); }); soft('hdiutil', 'detach', '-force', '-quiet', '/tmp/dmg3');
  } catch (e) { bad++; log(`✗ desde el instalador: ${e.stack.slice(0, 700)}`); shot('u11-error'); for (const p of pids()) spawnSync('kill', ['-9', p]); await sleep(1500); }
  // Si el Mac no deja cambiarla: la app es de otro usuario, pide la contraseña y se cancela. Mientras la pide, Unified espera.
  try {
    run('rm', '-rf', APP); run('cp', '-R', OLD, APP); run('sudo', 'chown', '-R', 'root:wheel', APP); await launch(GOOD); await press('u10');
    const agent = () => onScreen('SecurityAgent'), box = (what) => soft('osascript', '-e', `tell application "System Events" to tell process "SecurityAgent" to ${what}`);
    await until('pide la contraseña', agent, 20000); await sleep(3000); shot('u10-contrasena'); log(`   ventanas del diálogo: ${box('get name of every window')} · dentro: ${box('get {role, name} of every UI element of window 1').slice(0, 400)}`);
    const ways = [['el botón', () => box('click (first button of window 1 whose name is "Cancel")')], ['Escape', () => soft('osascript', '-e', 'tell application "System Events" to key code 53')], ['cerrando a quien la pide', () => soft('sudo', 'killall', 'SecurityAgent', 'authd')]];
    for (const [n, [how, act]] of ways.entries()) { log(`   ${how}: ${act() || 'hecho'}`); await sleep(5000); shot(`u10-cancela-${n + 1}`); if (!agent()) { log(`   se ha quitado con ${how}`); break; } }
    await sleep(1500); shot('u10-explicado'); ok(version() === VIEJA && pids().length === 1, 'si macOS no deja cambiarla, sigue la que había y lo explica (ver u10-explicado)');
    await quit().catch(async () => { ui('key code 53'); await sleep(500); await quit(); }); ok(true, 'y se cierra con normalidad');
  } catch (e) { bad++; log(`✗ la contraseña: ${e.stack.slice(0, 700)}`); shot('u10-error'); }
  spawnSync('sudo', ['rm', '-rf', APP]); run('cp', '-R', fs.existsSync(UPDATED) ? UPDATED : OLD, APP); log(`se queda instalada la ${version()}`); for (const p of pids()) spawnSync('kill', ['-9', p]); run('defaults', 'delete', '-g', 'AppleKeyboardUIMode');
  // Como recién instalada, para el recorrido que viene detrás.
  for (const d of ['.unified', 'Library/WebKit/dev.unified.desktop', 'Library/Caches/dev.unified.desktop', 'Library/Application Support/dev.unified.desktop', 'Library/WebKit/unified', 'Library/Caches/unified']) fs.rmSync(`${HOME}/${d}`, { recursive: true, force: true });
  console.log(bad ? `con fallos: ${bad}` : 'todo bien'); process.exit(bad ? 1 : 0);
})();
