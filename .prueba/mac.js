// Recorre Unified ya instalada en el Mac, con los programas de verdad y las IA simuladas.
const { spawn, spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path'), assert = require('assert');
const R = process.env.RESULTADOS, HOME = process.env.HOME, APP = '/Applications/Unified.app'; const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now(); const log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`); const ok = (m) => log(`✓ ${m}`);
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: 'utf8', timeout: 25000, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }).trim();
const ui = (...lines) => run('osascript', ...['tell application "System Events" to tell (first process whose bundle identifier is "dev.unified.desktop")', ...lines, 'end tell'].flatMap((l) => ['-e', l]));
const shot = (name) => { try { run('screencapture', '-x', `${R}/${name}.png`); } catch (e) { log(`sin captura: ${e.message.slice(0, 150)}`); } };
const until = async (what, test, ms = 60000) => { const end = Date.now() + ms; let last; while (Date.now() < end) { try { const v = await test(); if (v) return v; } catch (e) { last = e.message.slice(0, 200); } await sleep(200); } throw new Error(`no llega a: ${what} ${last ?? ''}`); };
const procs = () => spawnSync('pgrep', ['-fl', '[.]local/.*(claude|codex)|codex exec|claude -p|sleep 7[0-9]'], { encoding: 'utf8' }).stdout.trim();
const pid = () => Number(spawnSync('pgrep', ['-x', 'unified'], { encoding: 'utf8' }).stdout.trim().split('\n')[0]);
const gone = async (what, ms) => { const t = Date.now(); while (procs() && Date.now() - t < ms) await sleep(100); assert.equal(procs(), '', `${what}: queda algo`); ok(`${what} (${Date.now() - t} ms)`); };
const mock = spawn('python3', ['mock.py', '8787'], { cwd: path.join(__dirname, 'mock'), env: { ...process.env, MOCK_LOG: '/tmp/mock-log' }, stdio: 'ignore' });

function project(where, name) {
  const dir = path.join(HOME, where, name), data = path.join(HOME, `datos ${name}`);
  fs.mkdirSync(dir, { recursive: true }); fs.mkdirSync(data); fs.writeFileSync(`${dir}/README.md`, '# Tienda\n'); fs.writeFileSync(`${dir}/precio.txt`, 'iva = 0\n');
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...a], { cwd: dir }); git('init', '-q', '-b', 'main', '.'); git('add', '-A'); git('commit', '-qm', 'inicial');
  fs.writeFileSync(`${data}/ajustes.json`, JSON.stringify({ last_project: dir, confirm_plan: false }));
  const jobs = () => fs.readdirSync(`${data}/encargos`).sort().map((id) => JSON.parse(fs.readFileSync(`${data}/encargos/${id}/encargo.json`, 'utf8')));
  const status = () => { const j = jobs().at(-1); const i = j.info ?? j; return `${i.claude.status} ${i.gpt.status}`; };
  return { dir, data, jobs, status };
}
const launch = async (p) => {
  const env = p ? { UNIFIED_HOME: p.data, ANTHROPIC_BASE_URL: 'http://127.0.0.1:8787', ANTHROPIC_API_KEY: 'sk-ant-mock', MOCK_KEY: 'x' } : {};
  run('open', '-a', APP, ...Object.entries(env).flatMap(([k, v]) => ['--env', `${k}=${v}`]));
  await until('ventana abierta', () => ui('count windows') !== '0', 30000); ui('set frontmost to true'); await sleep(3500);
};
const write = async (text) => { spawnSync('pbcopy', { input: text, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }); ui('set frontmost to true', 'keystroke "v" using command down'); await sleep(500); };
const quit = async () => { if (pid()) spawnSync('kill', ['-9', String(pid())]); await sleep(1500); };

// Pulsa en la ventana, contando desde su esquina inferior derecha.
const clickAt = (right, bottom) => { const [x, y, w, h] = `${ui('get position of window 1')}, ${ui('get size of window 1')}`.split(', ').map(Number); const at = [x + w - right, y + h - bottom];
  run('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); const p = $.CGPointMake(${at}); for (const type of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) { $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, type, p, $.kCGMouseButtonLeft)); delay(0.1); }`); return at; };
const signIn = () => {
  fs.mkdirSync(`${HOME}/.codex`, { recursive: true });
  fs.writeFileSync(`${HOME}/.codex/config.toml`, 'model = "gpt-mock"\nmodel_provider = "mock"\n[model_providers.mock]\nname = "mock"\nbase_url = "http://127.0.0.1:8787/v1"\nwire_api = "responses"\nenv_key = "MOCK_KEY"\n');
  fs.writeFileSync(`${HOME}/.codex/auth.json`, '{"auth_mode": "apikey", "OPENAI_API_KEY": "sk-mock-000"}');
};
const phases = {
  async bienvenida() {
    const dir = path.join(HOME, 'Proyectos', 'Elegida á'); fs.mkdirSync(dir, { recursive: true }); fs.writeFileSync(`${dir}/hola.txt`, 'hola\n');
    try {
      await launch(null); await sleep(1500); shot('0-bienvenida'); ok('primera apertura, sin sesiones (ver 0-bienvenida)');
      const at = clickAt(107, 51); await sleep(1800); log(`pulsa en ${at}; diálogos: ${ui('count sheets of window 1')}`);
      if (ui('count sheets of window 1') === '0') { run('osascript', '-e', `tell application "System Events" to click at {${at}}`); await sleep(1800); log(`otra vez, de la otra forma; diálogos: ${ui('count sheets of window 1')}`); } shot('0-dialogo');
      ui('keystroke "g" using {command down, shift down}'); await sleep(1000); spawnSync('pbcopy', { input: dir, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }); ui('keystroke "a" using command down', 'keystroke "v" using command down'); await sleep(900); shot('0-dialogo-2');
      ui('key code 36'); await sleep(1200); ui('key code 36'); await sleep(1500); shot('0-elegida');
      const settings = JSON.parse(fs.readFileSync(`${HOME}/.unified/ajustes.json`, 'utf8')); assert.equal(path.normalize(settings.last_project).normalize('NFC'), dir.normalize('NFC')); ok('elige la carpeta con el diálogo del Mac');
    } finally { await quit(); signIn(); }
  },
  async trabajo() {
    const p = project('Proyectos', 'Mi tienda ñ');
    try {
      await launch(p); shot('1-inicio'); ok('abre');
      const bar = ui('get name of menu bar items of menu bar 1'); log(`menú: ${bar}`);
      for (const m of ['Unified', 'Edición', 'Ventana']) log(`   ${m}: ${ui(`get name of menu items of menu 1 of menu bar item "${m}" of menu bar 1`)}`);
      const plan = { summary: 'Claude hace la portada y GPT el IVA.', tasks: [
        { agent: 'claude', title: 'Portada de la tienda', instructions: '«shell: ls» «write: web/index.html | <h1>Tienda</h1>» «sleep: 2» «say: He creado la **portada** en `web/index.html`.»' },
        { agent: 'gpt', title: 'Cálculo del IVA', instructions: '«write: src/iva.js | export const iva = 21» «sleep: 2» «shell: cat src/iva.js» «say: El IVA está en `src/iva.js`.»' }] };
      await write(`Monta una tienda. [[json: ${JSON.stringify(plan)}]]`); shot('2-escrito'); ui('key code 36');
      await until('trabajan las dos', () => p.status() === 'working working'); ok('trabajan a la vez'); for (const n of ['', 'b', 'c', 'd', 'e']) { await sleep(n ? 250 : 800); shot(`3${n}-trabajando`); }
      await until('acaban', () => p.status() === 'done done').catch((e) => { throw new Error(`${e.message} (${p.status()})`); }); await sleep(600); shot('4-terminado'); ok('acaban');
      const copies = run('find', `${p.data}/encargos`, '-name', 'index.html', '-o', '-name', 'iva.js').split('\n'); assert.equal(copies.length, 2); ok('cada una ha escrito en su copia');
    } finally { keep(p, 'trabajo'); await quit(); }
  },
  async cierres() {
    const p = project('Proyectos', 'Otra');
    const work = async (n) => { await write(`[[json: {"summary": "Esperar.", "tasks": [{"agent": "claude", "title": "Uno", "instructions": "«shell: sleep ${n}»"}, {"agent": "gpt", "title": "Dos", "instructions": "«shell: sleep ${n}»"}]}]]`); ui('key code 36'); await until('trabajan', () => p.status() === 'working working' && procs().split(`sleep ${n}`).length > 2); await sleep(700); };
    try {
      await launch(p); await work(71); log(`mientras trabajan:\n            ${procs().replace(/\n/g, '\n            ')}`);
      ui('set value of attribute "AXMinimized" of window 1 to true'); await sleep(1500); run('open', '-a', APP); await sleep(1800); assert.equal(ui('get value of attribute "AXMinimized" of window 1'), 'false'); ok('al pulsar el Dock, la ventana minimizada vuelve');
      ui('set frontmost to true', 'keystroke "q" using command down'); await sleep(1300); shot('5-salir'); assert(pid() && procs(), 'se ha cerrado sin preguntar'); ok('⌘Q con trabajo en marcha pregunta');
      log(`botones: ${ui('get name of buttons of sheet 1 of window 1')}`); ui('click button "Seguir" of sheet 1 of window 1'); await sleep(1000); assert(pid() && procs()); ok('«Seguir» no cierra nada');
      ui('keystroke "q" using command down'); await sleep(1200); const t = Date.now(); ui('click button "Parar y cerrar" of sheet 1 of window 1'); await until('se cierra', () => !pid(), 9000); ok(`«Parar y cerrar» cierra (${Date.now() - t} ms)`); await gone('y no deja nada trabajando', 1500);
      await launch(p); await write('x'); ui('keystroke "a" using command down', 'key code 51', 'keystroke "n" using command down'); await sleep(400); await work(72); shot('6-otra-vez');
      spawnSync('kill', ['-9', String(pid())]); await gone('si Unified muere de golpe, no queda ninguna IA trabajando sola', 7000); await sleep(1000);
      await launch(p); shot('7-reabierto'); ok('al reabrir, el encargo sigue ahí (ver 7-reabierto)');
      ui('keystroke "q" using command down'); await until('se cierra', () => !pid(), 5000); ok('⌘Q sin trabajo en marcha cierra sin preguntar');
    } finally { keep(p, 'cierres'); await quit(); }
  },
  async descargada() {
    // Como si la hubiera bajado el navegador: macOS la frena la primera vez.
    log(run('bash', '-c', 'spctl --status 2>&1; sysctl -n machdep.cpu.brand_string; sw_vers -productVersion'));
    run('bash', '-c', `mkdir -p /tmp/bajada && cp -R ${APP} /tmp/bajada/ && xattr -w com.apple.quarantine "0083;$(printf %x $(date +%s));Safari;$(uuidgen)" /tmp/bajada/Unified.app`);
    spawnSync('open', ['/tmp/bajada/Unified.app'], { timeout: 15000 }); await sleep(6000); shot('9-descargada'); ok(`abierta como recién bajada: ${pid() ? 'arranca' : 'macOS la frena'} (ver 9-descargada)`); await quit();
  },
  async documentos() { const p = project('Documents', 'En documentos'); try { run('open', '-a', APP, '--env', `UNIFIED_HOME=${p.data}`); await sleep(5000); shot('8-permiso'); ok('permiso de la carpeta Documentos (ver 8-permiso)'); } finally { await quit(); } },
};
function keep(p, name) { try { p.jobs().forEach((j, n) => fs.writeFileSync(`${R}/${name}-${n}.json`, JSON.stringify(j, null, 1))); } catch {} }
(async () => {
  let failed = 0;
  for (const [name, phase] of Object.entries(phases)) { log(`--- ${name}`); try { await phase(); } catch (e) { failed++; log(`✗ ${name}: ${e.stack}`); shot(`error-${name}`); } }
  mock.kill(); log(failed ? `${failed} fases con fallos` : 'todo bien'); process.exit(failed ? 1 : 0);
})();
