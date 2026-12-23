// Recorre Unified ya instalada en el Mac, con los programas de verdad y las IA simuladas.
const { spawn, spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path'), assert = require('assert'); const six = require('./seis.js');
const R = process.env.RESULTADOS, HOME = process.env.HOME, APP = '/Applications/Unified.app'; const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const t0 = Date.now(); const log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`); const ok = (m) => log(`✓ ${m}`);
const run = (cmd, ...args) => execFileSync(cmd, args, { encoding: 'utf8', timeout: 25000, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }).trim();
const tell = (...lines) => run('osascript', ...['tell application "System Events" to tell (first process whose bundle identifier is "dev.unified.desktop")', ...lines, 'end tell'].flatMap((l) => ['-e', l]));
// A veces System Events tarda en ver la ventana, sobre todo en los Mac con Intel de GitHub.
const ui = (...lines) => { for (let i = 0; ; i++) try { return tell(...lines); } catch (e) { if (i > 11 || !/-1719/.test(e.message)) throw e; spawnSync('sleep', ['0.5']); } };
// La misma ventana en todos: las pantallas de GitHub no son iguales, y se pulsa por su sitio.
const place = () => { ui('set position of window 1 to {0, 31}', 'set size of window 1 to {1024, 677}'); return ui('get size of window 1'); };
const shot = (name) => { try { run('screencapture', '-x', `${R}/${name}.png`); } catch (e) { log(`sin captura: ${e.message.slice(0, 150)}`); } };
const until = async (what, test, ms = 60000) => { const end = Date.now() + ms; let last; while (Date.now() < end) { try { const v = await test(); if (v) return v; } catch (e) { last = e.message.slice(0, 200); } await sleep(200); } throw new Error(`no llega a: ${what} ${last ?? ''}`); };
const all = () => spawnSync('pgrep', ['-fl', '[.](local|grok|kimi-code)/|(claude|codex|agy|antigravity|grok|agent-host|kimi|vibe-acp) |sleep 7[0-9]'], { encoding: 'utf8' }).stdout.trim().split('\n').filter((l) => l && !/mock[.]py|programas[.]js|mac[.]js/.test(l));
const before = new Set(all().map((l) => l.split(' ')[0])); const procs = () => all().filter((l) => !before.has(l.split(' ')[0])).join('\n');
const pid = () => Number(spawnSync('pgrep', ['-x', 'unified'], { encoding: 'utf8' }).stdout.trim().split('\n')[0]);
const gone = async (what, ms) => { const t = Date.now(); while (procs() && Date.now() - t < ms) await sleep(100); if (procs()) throw new Error(`${what}: queda\n            ${procs().replace(/\n/g, '\n            ')}`); ok(`${what} (${Date.now() - t} ms)`); };
const mock = spawn('python3', ['mock.py', '8787'], { cwd: path.join(__dirname, 'mock'), env: { ...process.env, MOCK_LOG: path.join(R, '..', 'mock-log') }, stdio: 'ignore' });

function project(where, name, settings = {}, files = {}) {
  const dir = path.join(HOME, where, name), data = path.join(HOME, `datos ${name}`);
  fs.mkdirSync(dir, { recursive: true }); fs.mkdirSync(data); fs.writeFileSync(`${dir}/README.md`, '# Tienda\n'); fs.writeFileSync(`${dir}/precio.txt`, 'iva = 0\n'); for (const [f, text] of Object.entries(files)) fs.writeFileSync(`${dir}/${f}`, text);
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...a], { cwd: dir }); git('init', '-q', '-b', 'main', '.'); git('add', '-A'); git('commit', '-qm', 'inicial');
  fs.writeFileSync(`${data}/ajustes.json`, JSON.stringify({ last_project: dir, confirm_plan: false, ...settings }));
  const jobs = () => fs.readdirSync(`${data}/encargos`).sort().map((id) => JSON.parse(fs.readFileSync(`${data}/encargos/${id}/encargo.json`, 'utf8')));
  const status = () => { const j = jobs().at(-1); const i = j.info ?? j; return `${i.claude.status} ${i.gpt.status}`; };
  const are = (word, who = six.ALL) => { const j = jobs().at(-1); return who.every((a) => j[a].status === word); };
  return { dir, data, jobs, status, are };
}
const launch = async (p) => {
  const env = p ? { UNIFIED_HOME: p.data, ...six.SESSIONS } : {};
  run('open', '-a', APP, ...Object.entries(env).flatMap(([k, v]) => ['--env', `${k}=${v}`]));
  await until('ventana abierta', () => ui('count windows') !== '0', 30000); ui('set frontmost to true'); place(); await sleep(3500);
};
const write = async (text) => { spawnSync('pbcopy', { input: text, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }); ui('set frontmost to true', 'keystroke "v" using command down'); await sleep(500); };
// Hasta que no ha comprobado los programas no deja enviar, y la primera vez el Mac los examina enteros: insiste con Intro hasta que haya otro encargo.
const send = async (p, text, shown) => {
  const count = () => { try { return fs.readdirSync(`${p.data}/encargos`).filter((id) => fs.existsSync(`${p.data}/encargos/${id}/encargo.json`)).length; } catch { return 0; } }; const was = count(), t = Date.now();
  await write(text); if (shown) shot(shown); await until('se envía', async () => { ui('set frontmost to true', 'key code 36'); for (let i = 0; i < 10 && count() === was; i++) await sleep(150); return count() > was; }, 45000); if (Date.now() - t > 4000) log(`   se ha podido enviar a los ${Date.now() - t} ms`);
};
const quit = async () => { if (pid()) spawnSync('kill', ['-9', String(pid())]); await sleep(1500); };

// Pulsa en la ventana, contando desde su esquina inferior derecha.
const clickAt = (right, bottom) => { const [x, y, w, h] = `${ui('get position of window 1')}, ${ui('get size of window 1')}`.split(', ').map(Number); return clickOn([x + w - right, y + h - bottom]); };
const clickOn = (at) => {
  run('osascript', '-l', 'JavaScript', '-e', `ObjC.import('CoreGraphics'); const p = $.CGPointMake(${at}); for (const type of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) { $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, type, p, $.kCGMouseButtonLeft)); delay(0.1); }`); return at; };
// Lo mismo, desde la de arriba a la izquierda. La página no se puede leer desde fuera en estos Mac: se prueba en varios sitios hasta que hace efecto.
const clickFrom = (left, top) => { const [x, y] = ui('get position of window 1').split(', ').map(Number); return clickOn([x + left, y + top]); };
const press = async (what, places, worked) => { for (const place of places) { const at = clickFrom(...place); const done = await worked(); log(`   pulsa en ${at}: ${done ? 'sí' : 'no'}`); if (done) return; } throw new Error(`no acierto con ${what}`); };
/** Con qué trabaja cada una, según se lo ha dicho su programa a Unified. */
const known = (p) => Object.fromEntries(Object.entries(JSON.parse(fs.readFileSync(`${p.data}/modelos.json`, 'utf8'))).filter(([, m]) => m).map(([a, m]) => [a, (m.models ?? m).own]).filter(([, own]) => own));
const learnt = async (p, who) => { const t = Date.now(); await until('sabe con qué modelo trabajan', () => who.every((a) => known(p)[a]), 60000).catch((e) => { throw new Error(`${e.message} (${Object.keys(known(p))})`); }); const own = known(p); log(`   sus modelos, a los ${((Date.now() - t) / 1000).toFixed(1)} s de abrirse: ${who.map((a) => `${a}: ${own[a].name} ${own[a].effort ?? '-'}`).join(' · ')}`); return own; };
const LOG = path.join(R, '..', 'mock-log'); // Medido en las fotos de estos Mac: 1024 x 768 y la ventana desde el borde del menú
const GUIA = [[703, 254], [692, 254], [714, 254], [703, 275], [692, 275], [714, 275], [703, 264], [703, 244]], MODELO = [[250, 76], [240, 72], [262, 80], [250, 84], [250, 66]];
const phases = {
  async guia() {   // Sin el programa: lo que explica, y que lo que se copia es lo que hay que pegar en la terminal
    const p = project('Proyectos', 'Sin nada', { team: ['grok'], grok: { program: '/no/está/programa' } });
    await launch(p); shot('g1-guia'); spawnSync('pbcopy', { input: 'nada' });
    await press('«Copiar»', GUIA, async () => { await sleep(500); return run('pbpaste') !== 'nada'; }); shot('g2-copiado'); const got = run('pbpaste'); log(`copiado: ${got}`);
    assert(/^curl .+ \| (ba)?sh$/.test(got) && fs.readFileSync(path.join(__dirname, 'text.js'), 'utf8').includes(got), 'no es la orden de la guía'); ok('sin instalar, explica cómo, y «Copiar» deja la orden en el portapapeles del Mac');
  },
  async modelos() {
    const p = project('Proyectos', 'Con otro modelo'), settings = () => JSON.parse(fs.readFileSync(`${p.data}/ajustes.json`, 'utf8')).claude ?? {};
    try {
      await launch(p); await learnt(p, ['claude', 'gpt']); await sleep(1200); shot('m1-etiquetas'); let n = 0;
      await press('el modelo de Claude', MODELO, async () => { n++; await sleep(1200); shot(`m2-lista-${n}`); ui('key code 125'); ui('key code 125'); await sleep(300); shot(`m3-lista-${n}`); ui('key code 36'); await sleep(900); return settings().model; }); shot('m4-elegido');
      await until('se guarda', () => settings().model, 5000); log(`elegido: ${settings().model}`); ok('con el ratón se abre la lista de modelos del Mac, y se elige otro'); const chosen = settings().model;
      await send(p, `Hola. ${`[[json: ${JSON.stringify({ summary: 'Saludar.', tasks: ['claude', 'gpt'].map((agent) => ({ agent, title: 'Saludar', instructions: 'marca-mac «say: Hecho.»' })) })}]]`}`); await until('acaban', () => p.status() === 'done done', 90000); await sleep(500); shot('m5-hecho');
      const got = six.asked(LOG, 'marca-mac'); log(`piden: claude ${six.told(got.claude)} · gpt ${six.told(got.gpt)}`); assert.equal(settings().model, chosen, 'al escribir ha cambiado el modelo'); assert(got.claude.model.includes(chosen), 'no trabaja con el elegido'); ok('se escribe el mensaje sin pulsar en ningún otro sitio, y trabaja con el que se ha elegido');
    } finally { keep(p, 'modelos'); }
  },
  async bienvenida() {
    const dir = path.join(HOME, 'Proyectos', 'Elegida á'); fs.mkdirSync(dir, { recursive: true }); fs.writeFileSync(`${dir}/hola.txt`, 'hola\n');
    try {
      await launch(null); await sleep(1500); shot('0-bienvenida'); ok('primera apertura, sin sesiones (ver 0-bienvenida)');
      const at = clickAt(107, 51), t = Date.now(); await until('sale el diálogo de abrir', () => tell('count sheets of window 1') !== '0', 9000).catch(() => {}); await sleep(900); log(`pulsa en ${at}; diálogos: ${ui('count sheets of window 1')}, a los ${((Date.now() - t) / 1000).toFixed(1)} s`);
      if (ui('count sheets of window 1') === '0') { run('osascript', '-e', `tell application "System Events" to click at {${at}}`); await sleep(1800); log(`otra vez, de la otra forma; diálogos: ${ui('count sheets of window 1')}`); } shot('0-dialogo');
      ui('keystroke "g" using {command down, shift down}'); await sleep(1000); spawnSync('pbcopy', { input: dir, env: { ...process.env, LC_ALL: 'en_US.UTF-8' } }); ui('keystroke "a" using command down', 'keystroke "v" using command down'); await sleep(900); shot('0-dialogo-2');
      ui('key code 36'); await sleep(1200); ui('key code 36'); await sleep(1500); shot('0-elegida');
      const settings = JSON.parse(fs.readFileSync(`${HOME}/.unified/ajustes.json`, 'utf8')); assert.equal(path.normalize(settings.last_project).normalize('NFC'), dir.normalize('NFC')); ok('elige la carpeta con el diálogo del Mac');
    } finally {}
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
      await send(p, `Monta una tienda. [[json: ${JSON.stringify(plan)}]]`, '2-escrito');
      await until('trabajan las dos', () => p.status() === 'working working'); ok('trabajan a la vez'); for (const n of ['', 'b', 'c', 'd', 'e']) { await sleep(n ? 250 : 800); shot(`3${n}-trabajando`); }
      await until('acaban', () => p.status() === 'done done').catch((e) => { throw new Error(`${e.message} (${p.status()})`); }); await sleep(600); shot('4-terminado'); ok('acaban');
      const copies = run('find', `${p.data}/encargos`, '-name', 'index.html', '-o', '-name', 'iva.js').split('\n'); assert.equal(copies.length, 2); ok('cada una ha escrito en su copia');
    } finally { keep(p, 'trabajo'); }
  },
  async cierres() {
    const p = project('Proyectos', 'Otra');
    const work = async (n) => { await send(p, `[[json: {"summary": "Esperar.", "tasks": [{"agent": "claude", "title": "Uno", "instructions": "«shell: sleep ${n}»"}, {"agent": "gpt", "title": "Dos", "instructions": "«shell: sleep ${n}»"}]}]]`); await until('trabajan', () => p.status() === 'working working' && procs().split(`sleep ${n}`).length > 2); await sleep(700); };
    try {
      await launch(p); await work(71); log(`mientras trabajan:\n            ${procs().replace(/\n/g, '\n            ')}`);
      ui('set value of attribute "AXMinimized" of window 1 to true'); await sleep(1500); run('open', '-a', APP); await sleep(1800); assert.equal(ui('get value of attribute "AXMinimized" of window 1'), 'false'); ok('al pulsar el Dock, la ventana minimizada vuelve');
      const asked = () => until('sale la pregunta', () => tell('count sheets of window 1') !== '0', 30000); ui('set frontmost to true', 'keystroke "q" using command down'); await asked(); await sleep(700); shot('5-salir'); assert(pid() && procs(), 'se ha cerrado sin preguntar'); ok('⌘Q con trabajo en marcha pregunta');
      log(`botones: ${ui('get name of buttons of sheet 1 of window 1')}`); ui('click button "Seguir" of sheet 1 of window 1'); await sleep(1000); assert(pid() && procs()); ok('«Seguir» no cierra nada');
      ui('set frontmost to true', 'keystroke "q" using command down'); await asked(); await sleep(700); const t = Date.now(); ui('click button "Parar y cerrar" of sheet 1 of window 1'); await until('se cierra', () => !pid(), 9000); ok(`«Parar y cerrar» cierra (${Date.now() - t} ms)`); await gone('y no deja nada trabajando', 1500);
      await launch(p); await write('x'); ui('keystroke "a" using command down', 'key code 51', 'keystroke "n" using command down'); await sleep(400); await work(72); shot('6-otra-vez');
      spawnSync('kill', ['-9', String(pid())]); await gone('si Unified muere de golpe, no queda ninguna IA trabajando sola', 7000); await sleep(1000);
      await launch(p); shot('7-reabierto'); ok('al reabrir, el encargo sigue ahí (ver 7-reabierto)');
      ui('keystroke "q" using command down'); await until('se cierra', () => !pid(), 5000); ok('⌘Q sin trabajo en marcha cierra sin preguntar');
    } finally { keep(p, 'cierres'); }
  },
  async seis() {
    const p = project('Proyectos', 'Las seis ñ', { team: six.ALL }, { 'tabla.txt': six.table(() => 0) });
    const plan = (summary, who, instructions) => `[[json: ${JSON.stringify({ summary, tasks: who.map((a) => ({ agent: a, title: `La parte de ${six.NAME[a]}`, instructions: instructions(a) })) })}]]`;
    const again = async () => { await write('x'); ui('keystroke "a" using command down', 'key code 51', 'keystroke "n" using command down'); await sleep(500); };
    const states = () => { const j = p.jobs().at(-1); return six.ALL.map((a) => `${a}: ${j[a].status}`).join(', '); };
    const done = (what, who, ms = 180000) => until(what, () => p.are('done', who), ms).catch((e) => { throw new Error(`${e.message} (${states()})`); });
    try {
      await launch(p); const own = await learnt(p, six.ALL); await sleep(1500); shot('s1-listas');
      const { text, tasks } = six.together(); await send(p, `${text} [[json: ${JSON.stringify({ summary: 'Cada parte va en su archivo.', tasks })}]]`); await until('trabajan las seis', () => p.are('working'), 120000); ok('Claude reparte y las seis trabajan a la vez'); await sleep(2500); shot('s2-trabajando');
      await done('acaban las seis'); await sleep(600); shot('s3-terminado'); const job = p.jobs().at(-1);
      for (const a of six.ALL) { log(`   ${a}: ${six.did(job, a).join(' · ')}`); assert.deepEqual(job[a].changes.map((c) => `${c.path} +${c.added} -${c.removed}`).sort(), [`src/${a}.js +1 -0`, 'tabla.txt +1 -1'], `${a}: no son sus dos cambios`); } assert(!fs.existsSync(`${p.dir}/src`)); ok('acaban, cada una con sus cambios y nada más');
      const got = six.asked(LOG, 'export const quien'); for (const a of six.ALL) { log(`   ${a}: dice ${own[a].name} ${own[a].effort ?? '-'}, y pide ${six.told(got[a])}`); assert(six.same({ model: own[a].name, effort: own[a].effort }, got[a]), `${a}: dice una cosa y pide otra`); } ok('cada una trabaja con el modelo que enseña la ventana');

      await again(); await send(p, `Fuera. ${plan('Que no salgan.', six.NEW, (a) => `«write: ../fuera-${a}-1.txt | x» «raw: ${HOME}/fuera-${a}.txt | x» «write: .git/fuera-${a}-3 | x» «write: dentro-${a}.txt | hola» «say: Hecho.»`)}`); await done('acaban las cuatro', six.NEW); const out = p.jobs().at(-1);
      for (const a of six.NEW) { log(`   ${a}: ${six.did(out, a).join(' · ')}`); assert.deepEqual(out[a].changes.map((c) => c.path), [`dentro-${a}.txt`], a); } assert.deepEqual([...six.hunt(p.data, /^fuera-/), ...fs.readdirSync(HOME).filter((f) => f.startsWith('fuera-'))], []); await sleep(500); shot('s4-fuera'); ok('ninguna de las cuatro nuevas escribe fuera de su copia');

      const five = six.ALL.filter((a) => a !== 'gemini'); await again(); await send(p, `Esperar. ${plan('Esperar.', five, () => '«shell: sleep 74» «shell: sleep 74» «shell: sleep 74»')}`);
      await until('cinco esperando', () => { const j = p.jobs().at(-1); const told = five.every((a) => six.did(j, a).some((x) => /sleep 74/.test(x))); return five.every((a) => j[a].status === 'working') && (told || procs().split('\n').filter((l) => /^\d+ (\S*\/)?sleep 74$/.test(l)).length >= 7); }, 120000); await sleep(1500); shot('s5-esperando'); log(`mientras trabajan:\n            ${procs().replace(/\n/g, '\n            ')}`);
      spawnSync('kill', ['-9', String(pid())]); await gone('si Unified muere de golpe con cinco trabajando, no queda ninguna', 9000);
    } finally { keep(p, 'seis'); }
  },
};
function keep(p, name) { try { p.jobs().forEach((j, n) => fs.writeFileSync(`${R}/${name}-${n}.json`, JSON.stringify(j, null, 1))); } catch {} }
(async () => {
  let failed = 0; const only = process.env.FASES?.trim().split(' ').filter(Boolean), order = ['guia', 'bienvenida', 'trabajo', 'cierres', 'seis', 'modelos'].filter((n) => !only?.length || only.includes(n));
  log(`antes de empezar: ${[...all()].map((l) => l.slice(0, 90)).join(' · ') || 'nada'}`); if (!order.includes('bienvenida')) six.signIn(HOME);
  for (const name of order) {
    if (name !== 'guia' && process.env.PROGRAMAS && !fs.existsSync(process.env.PROGRAMAS)) { await until('los programas instalados', () => fs.existsSync(process.env.PROGRAMAS), 240000); log('ya están los seis programas'); }
    log(`--- ${name}`); try { await phases[name](); } catch (e) { failed++; shot(`error-${name}`); log(`✗ ${name}: ${e.stack}`); }
    await quit(); if (name === 'bienvenida') six.signIn(HOME);
  }
  mock.kill(); log(failed ? `${failed} fases con fallos` : 'todo bien'); process.exit(failed ? 1 : 0);
})();
