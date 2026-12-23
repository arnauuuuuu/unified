// En el Mac con Intel de GitHub no se ven los diálogos del sistema que abre Unified (elegir carpeta, «Parar y cerrar»). ¿Le pasa a cualquier app o solo a la nuestra? TextEdit, de Apple, hace de comparación.
const { spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path');
const R = process.env.RESULTADOS, HOME = process.env.HOME, APP = '/Applications/Unified.app', LIMIT = Number(process.env.LIMITE || 100) * 1000; const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now(), log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`);
const run = (cmd, ...args) => { const r = spawnSync(cmd, args, { encoding: 'utf8', timeout: 25000, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }); if (r.status !== 0) throw new Error((r.stderr || String(r.error ?? r.signal)).trim().split('\n').at(-1).slice(0, 170)); return r.stdout.trim(); }, soft = (...a) => { try { return run(...a); } catch (e) { return `(${e.message})`; } };
const shot = (name) => soft('screencapture', '-x', `${R}/${name}.png`), pid = (n) => spawnSync('pgrep', ['-x', n], { encoding: 'utf8' }).stdout.trim().split('\n')[0];
const on = (app) => { const who = app === 'TextEdit' ? 'process "TextEdit"' : '(first process whose bundle identifier is "dev.unified.desktop")'; return (...lines) => run('osascript', ...[`tell application "System Events" to tell ${who}`, ...lines, 'end tell'].flatMap((l) => ['-e', l])); };
const until = async (what, test, ms = 40000) => { const end = Date.now() + ms; let last; while (Date.now() < end) { try { const v = await test(); if (v) return v; } catch (e) { last = e.message; } await sleep(250); } throw new Error(`no llega a: ${what} ${last ?? ''}`); };
const mouse = (x, y) => run('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); const p = $.CGPointMake(${x}, ${y}); for (const type of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) { $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, type, p, $.kCGMouseButtonLeft)); delay(0.1); }`);
// Las ventanas que hay de verdad en la pantalla, según WindowServer, sin pasar por la accesibilidad.
const windows = (n) => soft('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); const l = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0))); l.filter((w) => new RegExp('${n}|panel|openAndSave', 'i').test(w.kCGWindowOwnerName)).map((w) => w.kCGWindowOwnerName + ' ' + w.kCGWindowBounds.Width + 'x' + w.kCGWindowBounds.Height + ' capa ' + w.kCGWindowLayer).join(' · ')`);
/** Hace algo que abre un diálogo y cuenta cuánto tarda en verse. */
const watch = async (name, app, proc, act, seen) => {
  const tell = on(app); log(`== ${name}`); shot(`${name}-0`); log(`   antes: ${windows(proc)}`); await act(tell); const t = Date.now(); let says, photos = [2, 8, 20, 45, 90], found, sampled = false;
  while (Date.now() - t < LIMIT) { let now; try { now = seen(tell); } catch (e) { now = `error: ${e.message}`; } if (now !== says) { says = now; log(`   a los ${((Date.now() - t) / 1000).toFixed(1)} s: ${now} · en pantalla: ${windows(proc)}`); } if (/^[1-9]/.test(now)) { found = Date.now() - t; break; }
    if (photos.length && Date.now() - t > photos[0] * 1000) shot(`${name}-${photos.shift()}`); if (!sampled && Date.now() - t > 6000) { sampled = true; soft('sample', pid(proc), '2', '-file', `${R}/${name}-muestra.txt`); } await sleep(300); }
  await sleep(1200); shot(`${name}-fin`); log(`   ${found === undefined ? `✗ no se ve en ${LIMIT / 1000} s` : `✓ se ve a los ${(found / 1000).toFixed(1)} s`} · en pantalla: ${windows(proc)}`); return tell;
};
const step = async (f) => { try { await f(); } catch (e) { log(`✗ ${e.message}`); shot(`error-${Date.now() - t0}`); } };
(async () => {
  log(`macOS ${run('sw_vers', '-productVersion')} · ${run('uname', '-m')}`); fs.writeFileSync(`${HOME}/nota.txt`, 'hola\n'); const sheets = (tell) => tell('count sheets of window 1');
  const round = async (n) => {
    await step(async () => { run('open', '-a', 'TextEdit', `${HOME}/nota.txt`); const tell = on('TextEdit'); await until('TextEdit abierto', () => tell('count windows') !== '0'); await sleep(1500);
      await watch(`${n}-textedit-abrir`, 'TextEdit', 'TextEdit', (t) => t('set frontmost to true', 'keystroke "o" using command down'), (t) => String(Number(t('count windows')) - 1)); soft('osascript', '-e', 'tell application "System Events" to key code 53'); await sleep(1500);
      await watch(`${n}-textedit-guardar`, 'TextEdit', 'TextEdit', async (t) => { t('set frontmost to true', 'keystroke "s" using {command down, shift down}'); }, sheets); soft('osascript', '-e', 'tell application "System Events" to key code 53'); await sleep(1000); });
    soft('kill', '-9', pid('TextEdit')); await sleep(1000);
    await step(async () => { fs.rmSync(`${HOME}/.unified`, { recursive: true, force: true }); run('open', APP); const tell = on('Unified'); await until('Unified abierta', () => tell('count windows') !== '0'); tell('set frontmost to true'); tell('set position of window 1 to {0, 31}'); tell('set size of window 1 to {1024, 677}'); await sleep(4500);
      const [x, y] = tell('get position of window 1').split(', ').map(Number), [w, h] = tell('get size of window 1').split(', ').map(Number);
      await watch(`${n}-unified-carpeta`, 'Unified', 'unified', () => mouse(x + w - 107, y + h - 51), sheets); soft('osascript', '-e', 'tell application "System Events" to key code 53'); await sleep(1000); });
    soft('kill', '-9', pid('unified')); await sleep(1500);
    // Con una IA trabajando, ⌘Q pregunta.
    await step(async () => { const bin = `${HOME}/mentira`, dir = `${HOME}/Tienda`, data = `${HOME}/.unified`; for (const d of [bin, dir, data]) fs.mkdirSync(d, { recursive: true }); for (const a of ['claude', 'codex']) { fs.copyFileSync(path.join(__dirname, 'ia-de-prueba.sh'), `${bin}/${a}`); fs.chmodSync(`${bin}/${a}`, 0o755); }
      fs.writeFileSync(`${dir}/hola.txt`, 'hola\n'); if (!fs.existsSync(`${dir}/.git`)) for (const a of [['init', '-q', '-b', 'main', '.'], ['add', '-A'], ['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'inicial']]) execFileSync('git', a, { cwd: dir });
      fs.writeFileSync(`${data}/ajustes.json`, JSON.stringify({ last_project: dir, confirm_plan: false, team: ['claude'], claude: { program: `${bin}/claude` }, gpt: { program: `${bin}/codex` } }));
      run('open', APP); const tell = on('Unified'); await until('Unified abierta', () => tell('count windows') !== '0'); tell('set frontmost to true'); await sleep(4500); spawnSync('pbcopy', { input: 'Espera\nclaude: sleep 600\ngpt: sleep 600' }); tell('keystroke "v" using command down'); await sleep(500); tell('key code 36'); await sleep(3500);
      log(`   trabajando: ${spawnSync('pgrep', ['-fl', 'sleep 600'], { encoding: 'utf8' }).stdout.trim().split('\n')[0] || 'nada'}`);
      await watch(`${n}-unified-salir`, 'Unified', 'unified', (t) => t('set frontmost to true', 'keystroke "q" using command down'), sheets); });
    soft('kill', '-9', pid('unified')); soft('pkill', '-f', 'sleep 600'); await sleep(1500);
  };
  await round('a'); await round('b'); log('LISTO'); process.exit(0);
})();
