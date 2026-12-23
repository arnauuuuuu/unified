// Recorre Unified ya instalada en Windows, con los programas de verdad y las IA simuladas.
const { spawn, spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path'), assert = require('assert');
const { connect, sleep } = require(process.env.MANDO || './cdp.js'); const six = require('./seis.js');
const R = process.env.RESULTADOS, HOME = process.env.USERPROFILE, APP = process.env.UNIFIED_EXE;
const t0 = Date.now(); const log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`); const ok = (m) => log(`✓ ${m}`);
const ps = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { encoding: 'utf8' }).trim();
const desktop = (name) => { try { ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $m=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($m).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); $m.Save('${R}\\${name}.png')`); } catch (e) { log(`sin captura del escritorio: ${e.message.slice(0, 200)}`); } };
let before = new Set();   // los que ya hubiera antes de empezar, que no son de Unified
const procs = (re) => { const all = JSON.parse(ps(`[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine | ConvertTo-Json -Compress`)); return all.filter((p) => !before.has(p.ProcessId) && re.test(`${p.Name} ${p.CommandLine ?? ''}`) && !/Get-CimInstance|windows\.js|mock\.py/.test(p.CommandLine ?? '')); };
const show = (list) => list.map((p) => `${p.ProcessId}<${p.ParentProcessId} ${p.Name} ${(p.CommandLine ?? '').slice(0, 110)}`).join('\n            ');
const IAS = /^(claude|codex|agy|antigravity|grok|agent|agent-host|gork|kimi|vibe|mistral|python|uv)[^ ]*\.exe |(claude|codex)\.cmd|codex\.js|claude-code|sleep(\.exe"?)? 7\d/i;
const gone = async (what, re = IAS, ms = 9000) => { const t = Date.now(); let left; while ((left = procs(re)).length && Date.now() - t < ms) await sleep(200); if (left.length) throw new Error(`${what}: queda\n            ${show(left)}`); ok(`${what} (${Date.now() - t} ms)`); };

const mock = spawn('python', ['mock.py', '8787'], { cwd: path.join(__dirname, 'mock'), env: { ...process.env, PYTHONUTF8: '1', MOCK_LOG: path.join(R, '..', 'mock-log') }, stdio: 'ignore' });
let port = Number(process.env.PUERTO ?? 9300);
const clipboard = () => ps('[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw');
const windows = () => ps(`[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object { $_.ProcessName + ' «' + $_.MainWindowTitle + '»' }) -join ' · '`);
const keys = (text, title = 'Elige la carpeta del proyecto') => ps(`Add-Type -AssemblyName System.Windows.Forms; $null = (New-Object -ComObject WScript.Shell).AppActivate('${title}'); Start-Sleep -Milliseconds 300; [Windows.Forms.SendKeys]::SendWait('${text}')`);
// Escribe la carpeta en su casilla y pulsa «Seleccionar carpeta», con los mensajes de Windows de toda la vida.
const PICK = String.raw`$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8
Add-Type -TypeDefinition @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class D {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, P p, IntPtr l);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] public static extern IntPtr Set(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] static extern IntPtr Get(IntPtr h, uint m, IntPtr w, StringBuilder l);
  [DllImport("user32.dll", EntryPoint="PostMessageW")] public static extern bool Post(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static string Text(IntPtr h) { var s = new StringBuilder(600); Get(h, 0x0D, (IntPtr)600, s); return s.ToString(); }
  static string Class(IntPtr h) { var c = new StringBuilder(99); GetClassName(h, c, 99); return c.ToString(); }
  public static IntPtr Child(IntPtr d, string cls, int id) { IntPtr f = IntPtr.Zero; EnumChildWindows(d, (h, l) => { if (Class(h) == cls && GetDlgCtrlID(h) == id) { f = h; return false; } return true; }, IntPtr.Zero); return f; }
  public static string Tree(IntPtr d) { var o = new StringBuilder(); EnumChildWindows(d, (h, l) => { if (IsWindowVisible(h)) o.AppendFormat("{0}#{1} [{2}] · ", Class(h), GetDlgCtrlID(h), Text(h)); return true; }, IntPtr.Zero); return o.ToString(); }
}
'@
$t='Elige la carpeta del proyecto'; $h=[D]::FindWindow('#32770',$t); if ($h -eq [IntPtr]::Zero) { throw 'no hay diálogo' }
"controles: $([D]::Tree($h))"
$e=[D]::Child($h,'Edit',1152); $b=[D]::Child($h,'Button',1); if ($e -eq [IntPtr]::Zero -or $b -eq [IntPtr]::Zero) { throw 'sin casilla o sin botón' }
$null=[D]::Set($e,0x0C,[IntPtr]::Zero,'{dir}'); Start-Sleep -Milliseconds 400; "escrito: $([D]::Text($e))"
foreach ($n in 1..4) {
  if ($n % 2) { $null=[D]::Post($b,0xF5,[IntPtr]::Zero,[IntPtr]::Zero) } else { $null=[D]::Post($h,0x111,[IntPtr]1,$b) }
  Start-Sleep -Milliseconds 1300; if ([D]::FindWindow('#32770',$t) -eq [IntPtr]::Zero) { "cerrado a la $n"; break }; "sigue abierto tras la $($n): $([D]::Text($e))"
}`;
const pick = (dir) => { const r = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(PICK.replace('{dir}', dir), 'utf16le').toString('base64')], { encoding: 'utf8' }); log(`diálogo:\n            ${r.stdout.trim().replace(/\r?\n/g, '\n            ')}`); if (r.status) throw new Error(`diálogo: ${r.stderr.replace(/<[^>]+>|_x000D__x000A_/g, ' ').slice(0, 900)}`); };
const SESSIONS = six.SESSIONS;
// Sin las carpetas del usuario en el PATH, como cuando los programas se acaban de instalar: los tiene que encontrar ella.
const PATH = Object.keys(process.env).find((k) => /^path$/i.test(k)), BARE = Object.fromEntries(Object.entries(process.env).map(([k, v]) => [k, k === PATH ? v.split(path.delimiter).filter((d) => !d.toLowerCase().startsWith(HOME.toLowerCase())).join(path.delimiter) : v]));
// El navegador que Unified lleva dentro tarda un poco en cerrarse detrás de ella.
const WEB = /^msedgewebview2\.exe .*dev\.unified\.desktop/i, port_of = (p) => p.CommandLine?.match(/--remote-debugging-port=(\d+)/)?.[1];
async function rested() { const t = Date.now(); let left; while ((left = procs(WEB)).length && Date.now() - t < 20000) await sleep(250); if (left.length || Date.now() - t > 3000) log(`   el navegador de dentro, a los ${Date.now() - t} ms: ${left.length ? show(left) : 'cerrado'}`); }
async function launch(data, extra = SESSIONS) {
  await rested(); const env = { ...BARE, ...extra, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${++port}` }; if (data) env.UNIFIED_HOME = data;
  const child = spawn(APP, [], { env, stdio: 'ignore' });
  child.exited = new Promise((r) => child.on('exit', (code) => r(code)));
  const app = await connect([port, port - 1], R).catch((e) => { log(`   sin ventana. Navegador de dentro: ${procs(WEB).map((p) => `${p.ProcessId}<${p.ParentProcessId} puerto ${port_of(p) ?? '-'}`).join(' · ') || 'nada'}`); desktop(`sin-ventana-${port}`); child.kill(); throw e; }); app.child = child;
  const state = (a) => `document.querySelector('.lane.${a} .state')?.textContent`;
  app.is = (a, text, ms) => app.until(`return ${state(a)} === ${JSON.stringify(text)}`, `${a}: ${text}`, ms).catch(async (e) => { throw new Error(`${e.message} (está en «${await app.run(`return ${state(a)}`)}»)`); });
  app.both = async (text, ms) => { await Promise.all([app.is('claude', text, ms), app.is('gpt', text, ms)]); };
  app.say = async (who, text) => { await app.click('.targets label', who); await app.type('.composer textarea', text); await app.click('.composer .primary'); };
  return app;
}
function shop(name) {
  const dir = path.join(HOME, 'Documents', name), data = path.join(HOME, `datos ${name}`);
  for (const d of [dir, data]) fs.rmSync(d, { recursive: true, force: true });
  fs.mkdirSync(path.join(dir, 'node_modules', 'paquete'), { recursive: true }); fs.mkdirSync(data);
  const write = (f, t) => fs.writeFileSync(path.join(dir, f), t);
  write('README.md', '# Tienda\r\n\r\nUna tienda.\r\n'); write('precio.txt', 'moneda = euro\r\niva = 0\r\ndescuento = 0\r\n'); write('.gitignore', 'node_modules/\n.env\n'); write('.env', 'CLAVE=1\n'); write('node_modules/paquete/index.js', 'x\n');
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...a], { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  git('init', '-q', '-b', 'main', '.'); git('add', '-A'); git('commit', '-qm', 'inicial'); fs.appendFileSync(path.join(dir, 'README.md'), 'sin guardar en git\r\n');
  fs.writeFileSync(path.join(data, 'ajustes.json'), JSON.stringify({ last_project: dir }));
  return { dir, data, git, read: (f) => fs.readFileSync(path.join(dir, f), 'utf8'), has: (f) => fs.existsSync(path.join(dir, f)) };
}
const phases = {
  async bienvenida() {
    const app = await launch(null, {});
    try {
      await app.both('Sin sesión iniciada', 60000); ok('primera apertura: encuentra los dos programas recién instalados, y sin sesión'); await sleep(400); desktop('escritorio-0'); await app.shot('0-bienvenida');
      const commands = await app.run(`return [...document.querySelectorAll('.command code')].map((e) => e.textContent)`); log(`órdenes para entrar: ${commands.join('  |  ')}`);
      for (const c of commands) assert(fs.existsSync(c.match(/^& "(.+)" /)[1]), `no existe: ${c}`); assert.equal(commands.length, 2);
      log(ps(`${commands[0].replace(/auth login$/, 'auth status')}; ${commands[1].replace(/login$/, '--version')}`).replace(/\s+/g, ' ')); ok('las órdenes de entrar valen tal cual en PowerShell');
      await app.click('.lane.claude a', 'Instrucciones oficiales'); await sleep(7000); desktop('escritorio-enlace'); log(`al pulsar un enlace, a la vista: ${windows()}`); log(`Unified: ${await app.run(`return (document.querySelector('[role=alert]')?.textContent ?? 'sin avisos') + ' · ' + location.href`)}`); spawnSync('taskkill', ['/F', '/IM', 'msedge.exe']); await sleep(500);
      const dir = path.join(HOME, 'Documents', 'Elegida á'); fs.mkdirSync(dir, { recursive: true }); fs.writeFileSync(path.join(dir, 'hola.txt'), 'hola\r\n');
      await app.click('main .primary', 'Abrir un proyecto'); await sleep(2500); desktop('escritorio-dialogo'); keys('{ESC}'); await sleep(700); assert(await app.run(`return !document.querySelector('.composer')`)); ok('el diálogo se puede cancelar');
      await app.click('main .primary', 'Abrir un proyecto'); await sleep(2000); pick(dir); await sleep(1500); desktop('escritorio-dialogo-2');
      await app.find('.project-node', 'Elegida á'); await app.shot('0-elegida'); ok('elige la carpeta con el diálogo de Windows');
      await app.until(`return document.querySelector('.composer') && true`, 'proyecto abierto'); assert(fs.existsSync(path.join(HOME, '.unified', 'ajustes.json'))); assert.equal(JSON.parse(fs.readFileSync(path.join(HOME, '.unified', 'ajustes.json'), 'utf8')).last_project, dir); ok(`guarda sus datos en ${path.join(HOME, '.unified')}: ${fs.readdirSync(path.join(HOME, '.unified')).join(', ')}`);
      await app.click('.foot button', 'Ajustes'); await app.find('dialog .chips'); for (const a of six.NEW) await app.click('dialog .chips span', six.NAME[a]); await sleep(300); await app.shot('0-ajustes'); await app.click('dialog .primary', 'Guardar');
      const { until } = six.hands(app); const out = await until((n) => Object.keys(n).length === 6 && !six.NEW.some((a) => /^(Comprobando)?$/.test(n[a])), 'los seis carriles', 60000); log(`las seis, sin sesión: ${JSON.stringify(out)}`); await sleep(500); await app.shot('0-seis-sin-sesion');
      const slow = ['gemini', 'grok', 'kimi'].filter((a) => out[a] !== 'Sin sesión iniciada'); if (slow.length) { const t = Date.now(), again = await app.run(`return window.__TAURI__.core.invoke('detect_tools')`); log(`   ${slow} no lo dijo a la primera; preguntando otra vez (${Date.now() - t} ms): ${JSON.stringify(six.ALL.map((a) => [a, again[a].state, again[a].version]))}`); for (const a of slow) assert.equal(again[a].state, 'logged_out', a); }
      assert.equal(out.mistral, 'Sin sesión iniciada'); ok('encuentra también los cuatro nuevos, y sin sesión');
      const more = await app.run(`return [...document.querySelectorAll('.command code')].map((e) => e.textContent)`); log(`órdenes para entrar:\n            ${more.join('\n            ')}`); assert.equal(more.length, 6); for (const c of more) assert(fs.existsSync(c.match(/^& "(.+)" /)[1]), `no existe: ${c}`);
      for (const a of six.ALL) { log(`   ${a}: ${(await app.run(`return document.querySelector('.lane.' + arguments[0] + ' .steps').innerText`, a)).replace(/\s*\n\s*/g, ' / ')}`); await app.click(`.lane.${a} .command button`, 'Copiar'); await app.find(`.lane.${a} .command button`, 'Copiado'); assert.equal(clipboard(), more[six.ALL.indexOf(a)], a); } ok('explica cómo entrar en cada una, y «Copiar» deja la orden tal cual en el portapapeles de Windows');
      const tools = await app.run(`return window.__TAURI__.core.invoke('detect_tools')`); log(`programas:\n            ${six.ALL.map((a) => `${a}: ${tools[a].version} ${tools[a].program}`).join('\n            ')}`); ok('y las órdenes de entrar llevan a cada programa');
    } catch (e) { await app.shot('error-bienvenida').catch(() => {}); throw e; } finally { app.leave(); app.child.kill(); await sleep(2500); six.signIn(HOME); }
  },
  async reparto() {
    const p = shop('Mi tienda ñ'); const app = await launch(p.data);
    try {
      await app.both('Listo, con clave de API', 60000); ok('abre y encuentra los dos programas'); await sleep(300); desktop('escritorio-1'); await app.shot('1-inicio');
      const plan = { summary: 'Claude hace la portada y GPT el IVA.', tasks: [
        { agent: 'claude', title: 'Portada de la tienda', instructions: '«shell: ls» «write: web/index.html | <h1>Tienda</h1>» «read: README.md» «edit: README.md | Una tienda. | La mejor tienda.» «sleep: 1.5» «say: He creado la **portada** en `web/index.html`.»' },
        { agent: 'gpt', title: 'Cálculo del IVA', instructions: '«write: src/iva.js | export const iva = 21» «shell: cat src/iva.js» «shell: echo hola > suelto.txt» «edit: precio.txt | iva = 0 | iva = 21» «shell: git status --short» «say: El IVA está en `src/iva.js`.»' }] };
      await app.type('.composer textarea', `Monta una tienda. [[json: ${JSON.stringify(plan)}]]`); await app.click('.composer .primary');
      await app.until(`return document.querySelectorAll('.proposal .card').length === 2`, 'reparto propuesto', 60000); ok('Claude propone el reparto'); await app.shot('2-reparto');
      await app.click('.bar .primary', 'Empezar'); await app.is('claude', 'Trabajando'); ok('trabajan'); await sleep(1200); await app.shot('3-trabajando');
      await app.both('Ha terminado', 90000); await app.shot('4-terminado'); assert(!p.has('web') && !p.has('src')); ok('acaban, y el proyecto sigue intacto');
      await app.click('.lane.gpt footer .link'); await app.find('.file .plus', 'iva = 21'); await app.shot('5-cambios');
      await app.click('dialog header button', 'Abrir su copia'); await sleep(2500); desktop('escritorio-copia'); log(`al abrir su copia, a la vista: ${windows()}`); try { ps(`(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.Quit() }`); } catch {}
      await app.click('dialog header .quiet[aria-label="Cerrar"]'); ok('enseña los cambios de GPT');
      await app.click('.lane.claude footer button', 'Que lo revise GPT'); await app.find('.lane.gpt .card h3', 'Lo que ve en el trabajo de Claude'); await app.both('Ha terminado', 60000); await app.shot('6-revision'); ok('GPT revisa a Claude (solo lectura)');
      await app.click('.lane.claude footer .primary', 'Pasar a mi proyecto'); await app.find('.lane.claude .applied', 'En tu proyecto'); await app.click('.lane.gpt footer .primary', 'Pasar a mi proyecto'); await app.find('.lane.gpt .applied', 'En tu proyecto');
      assert.equal(p.read('README.md'), '# Tienda\r\n\r\nLa mejor tienda.\r\nsin guardar en git\r\n'); assert.equal(p.read('precio.txt'), 'moneda = euro\r\niva = 21\r\ndescuento = 0\r\n'); assert(p.read('web/index.html').includes('Tienda') && p.has('src/iva.js') && p.has('suelto.txt')); ok('los dos trabajos se juntan, y cada archivo conserva sus finales de línea');
      log(`git status del proyecto: ${p.git('status', '--short').replace(/\n/g, ' · ')}`);
      await app.click('.lane.claude .applied button', 'Deshacer'); await app.find('.lane.claude .applied', 'Deshecho'); assert(!p.has('web/index.html') && p.has('src/iva.js')); ok('deshace solo lo de Claude');
      await app.click('.job .remove'); await app.click('dialog .danger'); await app.until(`return document.querySelectorAll('.job').length === 0`, 'borrado'); await sleep(500);
      assert(p.has('node_modules/paquete/index.js'), 'se ha llevado por delante node_modules'); const left = fs.readdirSync(path.join(p.data, 'encargos')); assert.deepEqual(left, []); ok('borra el encargo y sus copias sin tocar node_modules');
    } catch (e) { await app.shot('error-reparto').catch(() => {}); throw e; } finally { keep(p, 'reparto'); app.leave(); app.child.kill(); await sleep(2500); }
  },
  async choque() {
    const p = shop('Otra tienda'); const app = await launch(p.data);
    try {
      await app.both('Listo, con clave de API', 60000);
      await app.say('Las dos', 'Pon el IVA. [[read: precio.txt]] [[edit: precio.txt | iva = 0 | iva = {yo}]]');
      await app.until(`return document.querySelectorAll('.lane footer').length === 2`, 'dos versiones', 60000); await app.both('Ha terminado');
      await app.click('.lane.claude footer .primary'); await app.find('.lane.claude .applied'); await app.click('.lane.gpt footer .primary'); await app.find('.lane.gpt .clash', 'precio.txt'); await app.shot('7-choque');
      assert.equal(p.read('precio.txt'), 'moneda = euro\r\niva = claude\r\ndescuento = 0\r\n'); ok('si chocan, avisa y no toca nada');
      await app.say('Las dos', '[[shell: sleep 71]]'); await app.both('Trabajando'); await app.find('.lane.claude .what', 'sleep 71'); await app.find('.lane.gpt .what', 'sleep 71'); await sleep(1500);
      log(`mientras trabajan:\n            ${show(procs(IAS))}`); log(`ventanas a la vista: ${windows()}`); await app.shot('8-parando');
      await app.click('.lane.claude header button', 'Parar'); await app.click('.lane.gpt header button', 'Parar'); await app.both('Parado', 9000); await gone('se paran, y también lo que habían lanzado', IAS, 3000);
    } catch (e) { await app.shot('error-choque').catch(() => {}); throw e; } finally { keep(p, 'choque'); app.leave(); app.child.kill(); await sleep(2500); }
  },
  async cierres() {
    const p = shop('Tercera'); let app = await launch(p.data);
    try {
      await app.both('Listo, con clave de API', 60000); await app.say('Las dos', '[[shell: sleep 72]]'); await app.both('Trabajando'); await app.find('.lane.gpt .what', 'sleep 72'); await app.find('.lane.claude .what', 'sleep 72'); await sleep(1000);
      const t = Date.now(); const second = spawn(APP, [], { env: { ...process.env, UNIFIED_HOME: p.data }, stdio: 'ignore' }); const code = await Promise.race([new Promise((r) => second.on('exit', r)), sleep(8000).then(() => 'no sale')]);
      desktop('escritorio-2'); if (code === 'no sale') second.kill(); assert.equal(code, 0, 'la segunda no sale sola'); ok(`una segunda apertura enseña la primera y se cierra (${Date.now() - t} ms)`);
      ps(`(Get-Process -Id ${app.child.pid}).CloseMainWindow()`); await sleep(1200); desktop('escritorio-3'); assert(procs(IAS).length, 'se ha cerrado sin preguntar'); ok('al cerrar con trabajo en marcha, pregunta (ver escritorio-3)');
      spawnSync('taskkill', ['/F', '/PID', String(app.child.pid)]); await gone('si Unified muere de golpe, no queda ninguna IA trabajando sola'); app.leave(); await sleep(2500);
      app = await launch(p.data); await app.click('.job button'); await app.both('Parado', 60000); await app.shot('9-reabierto'); ok('al reabrir, el encargo sigue ahí');
      ps(`(Get-Process -Id ${app.child.pid}).CloseMainWindow()`); assert.equal(await Promise.race([app.child.exited, sleep(6000).then(() => 'sigue abierta')]), 0); ok('sin trabajo en marcha, se cierra sin preguntar');
    } catch (e) { await app.shot('error-cierres').catch(() => {}); throw e; } finally { keep(p, 'cierres'); app.leave(); app.child.kill(); await sleep(1500); }
  },
};
/** Un guion entero de PowerShell, sin que las comillas y los saltos de línea se pierdan por el camino. */
const whole = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')], { encoding: 'utf8' }).trim();
// Con el ratón de verdad: la lista la pinta Windows, y desde dentro de la página no se ve.
const mouse = (pid, x, y) => whole(String.raw`$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class M {
  public struct P { public int X, Y; }
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref P p);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  public static string Click(IntPtr h, int x, int y) { SetProcessDPIAware(); SetForegroundWindow(h); var p = new P { X = x, Y = y }; ClientToScreen(h, ref p); SetCursorPos(p.X, p.Y); System.Threading.Thread.Sleep(250); mouse_event(2, 0, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); mouse_event(4, 0, 0, 0, UIntPtr.Zero); return p.X + "," + p.Y; }
}
'@
[M]::Click((Get-Process -Id ${pid}).MainWindowHandle, ${x}, ${y})`);
const press = (text) => ps(`Add-Type -AssemblyName System.Windows.Forms; [Windows.Forms.SendKeys]::SendWait('${text}')`);
phases.lista = async () => {
  const p = shop('Con el ratón'), app = await launch(p.data);
  try {
    await app.until(`return document.querySelectorAll('.pick').length >= 3`, 'las etiquetas', 90000); await app.both('Listo, con clave de API', 60000); const own = await six.labels(app); log(`antes: claude ${six.told(own.claude)} · gpt ${six.told(own.gpt)}`);
    const open = async (n, photo) => { const at = await app.run(`const r = document.querySelectorAll('.lane.claude .pick')[arguments[0]].getBoundingClientRect(), k = devicePixelRatio; return [Math.round((r.x + r.width / 2) * k), Math.round((r.y + r.height / 2) * k)]`, n); log(`pulsa en ${mouse(app.child.pid, ...at)}`); await sleep(900); desktop(photo); };
    await open(0, 'escritorio-lista-modelo'); press('{DOWN}{DOWN}{ENTER}'); await sleep(700); const one = await six.labels(app); log(`tras elegir: claude ${six.told(one.claude)}`); assert.notEqual(one.claude.model, own.claude.model); ok('con el ratón se abre la lista de modelos de Windows, y se elige otro');
    await open(1, 'escritorio-lista-razonamiento'); press('{DOWN}{ENTER}'); await sleep(700); const two = await six.labels(app); log(`tras elegir: claude ${six.told(two.claude)}`); assert.notEqual(two.claude.effort, one.claude.effort); desktop('escritorio-lista-elegido'); ok('y lo mismo con el razonamiento');
    press('haz la portada'); await sleep(700); const written = await app.run(`return document.querySelector('.composer textarea').value`), after = await six.labels(app); desktop('escritorio-lista-escrito'); log(`escrito: «${written}», con claude ${six.told(after.claude)}`); assert.equal(written, 'haz la portada'); assert.equal(six.told(after.claude), six.told(two.claude)); ok('se escribe el mensaje sin pulsar en ningún otro sitio, y no cambia el modelo');
    const kept = JSON.parse(fs.readFileSync(path.join(p.data, 'ajustes.json'), 'utf8')).claude; log(`guardado: ${kept.model} ${kept.effort}`); assert(kept.model && kept.effort);
  } catch (e) { await app.shot('error-lista').catch(() => {}); throw e; } finally { app.leave(); app.child.kill(); await sleep(2500); }
};
phases.npm = async () => {
  // Como los tiene mucha gente: instalados con npm, que en Windows los deja como `.cmd`.
  const bin = path.join(process.env.APPDATA, 'npm'), t = Date.now();
  const out = spawnSync('npm install -g --no-fund --no-audit @openai/codex@0.179.0 @anthropic-ai/claude-code@2.1.355', { shell: true, encoding: 'utf8', env: { ...process.env, npm_config_prefix: bin }, timeout: 150000 });
  log(`npm: código ${out.status}, ${((Date.now() - t) / 1000).toFixed(0)} s · ${fs.existsSync(bin) ? fs.readdirSync(bin).join(', ') : ''} ${out.status ? out.stderr.slice(-600) : ''}`);
  const p = shop('Con npm'); const app = await launch(p.data, { ...SESSIONS, [PATH]: `${bin}${path.delimiter}${BARE[PATH]}` });
  try {
    await app.both('Listo, con clave de API', 60000); const tools = await app.run(`return window.__TAURI__.core.invoke('detect_tools')`);
    log(`programas: ${tools.claude.program} (${tools.claude.version}) · ${tools.gpt.program} (${tools.gpt.version})`); assert([tools.claude, tools.gpt].every((x) => x.program.toLowerCase().startsWith(bin.toLowerCase())), 'no usa los de npm');
    await app.until(`return document.querySelectorAll('.pick').length >= 3`, 'las etiquetas', 60000); const names = await six.labels(app); log(`con los de npm: claude ${six.told(names.claude)} · gpt ${six.told(names.gpt)}`); ok('con los de npm: también se sabe con qué modelo trabajan');
    const plan = { summary: 'Claude hace la portada y GPT el IVA.', tasks: [{ agent: 'claude', title: 'Portada de la tienda', instructions: '«shell: ls» «write: web/index.html | <h1>Tienda</h1>» «say: He creado la **portada**.»' }, { agent: 'gpt', title: 'Cálculo del IVA', instructions: '«write: src/iva.js | export const iva = 21» «shell: git status --short» «say: El IVA está en `src/iva.js`.»' }] };
    await app.type('.composer textarea', `Monta una tienda. [[json: ${JSON.stringify(plan)}]]`); await app.click('.composer .primary');
    await app.until(`return document.querySelectorAll('.proposal .card').length === 2`, 'reparto propuesto', 60000); ok('con los de npm: Claude propone el reparto'); await app.click('.bar .primary', 'Empezar'); await app.is('claude', 'Trabajando'); await app.both('Ha terminado', 90000);
    for (const a of ['claude', 'gpt']) { await app.click(`.lane.${a} footer .primary`, 'Pasar a mi proyecto'); await app.find(`.lane.${a} .applied`, 'En tu proyecto'); }
    assert(p.has('web/index.html') && p.has('src/iva.js')); ok('con los de npm: trabajan las dos y sus cambios llegan al proyecto');
    await app.say('Las dos', '[[shell: sleep 73]]'); await app.both('Trabajando'); await app.find('.lane.claude .what', 'sleep 73'); await app.find('.lane.gpt .what', 'sleep 73'); await sleep(1200); log(`mientras trabajan:\n            ${show(procs(IAS))}`);
    await app.click('.lane.claude header button', 'Parar'); await app.click('.lane.gpt header button', 'Parar'); await app.both('Parado', 9000); await gone('con los de npm: se paran, y también lo que habían lanzado', IAS, 3000);
  } catch (e) { await app.shot('error-npm').catch(() => {}); throw e; } finally { keep(p, 'npm'); app.leave(); app.child.kill(); await sleep(2500); }
};

// Con las seis: las mismas fases en todos los sistemas, y aquí lo que cambia en Windows.
const project = (name, files, settings = {}) => {
  const dir = path.join(HOME, 'Documents', name), data = path.join(HOME, `datos ${name}`);
  for (const d of [dir, data]) { fs.rmSync(d, { recursive: true, force: true }); fs.mkdirSync(d, { recursive: true }); }
  for (const [f, text] of Object.entries(files)) fs.writeFileSync(path.join(dir, f), text);
  const git = (...a) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...a], { cwd: dir, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  git('init', '-q', '-b', 'main', '.'); git('add', '-A'); git('commit', '-qm', 'inicial'); fs.writeFileSync(path.join(data, 'ajustes.json'), JSON.stringify({ last_project: dir, ...settings }));
  return { dir, data, git, read: (f) => fs.readFileSync(path.join(dir, f), 'utf8'), has: (f) => fs.existsSync(path.join(dir, f)) };
};
const kill = async (app, p, name) => { if (p) keep(p, name); app.leave(); spawnSync('taskkill', ['/F', '/PID', String(app.child.pid)]); await sleep(p ? 2500 : 0); };
Object.assign(phases, six.phases({ launch, project, ok, log, kill, desktop, home: HOME, busy: () => show(procs(IAS)), mockLog: path.join(R, '..', 'mock-log'), clipboard, gone: async (what, ms) => { await gone(what, IAS, ms); await sleep(2000); } }));

phases.actualiza = async () => {
  // Quien ya tuviera la 0.2.0 con un encargo, y le instale encima la de ahora.
  const installed = () => ps(`(Get-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Unified -ErrorAction SilentlyContinue).DisplayVersion`);
  const install = async (exe, version) => { const r = spawnSync(exe, ['/S'], { timeout: 60000 }); for (let i = 0; i < 60 && installed() !== version; i++) await sleep(500); assert.equal(installed(), version, `${exe}: código ${r.status}`); log(`instalada la ${version}`); };
  const now = installed(); spawnSync(path.join(path.dirname(APP), 'uninstall.exe'), ['/S']); for (let i = 0; i < 40 && fs.existsSync(APP); i++) await sleep(500); assert(!fs.existsSync(APP), 'no se desinstala'); await sleep(1500);
  await install(path.join(__dirname, 'instalador-0.2.0.exe'), '0.2.0'); const p = project('Tercera', { 'hola.txt': 'hola\n' }, six.OLD); let app = await launch(p.data);
  try {
    await six.before(app); ok('con la 0.2.0, un encargo de las seis'); app.leave(); app.child.kill(); await sleep(2500); await install('C:\\p\\instalador.exe', now); ok(`la ${now} se instala encima`);
    app = await launch(p.data); await six.after(app, p, path.join(R, '..', 'mock-log'), { log, ok });
  } catch (e) { await app.shot('error-actualiza').catch(() => {}); throw e; } finally { keep(p, 'actualiza'); app.leave(); app.child.kill(); await sleep(2500); }
};
function keep(p, name) { try { for (const id of fs.readdirSync(path.join(p.data, 'encargos'))) fs.copyFileSync(path.join(p.data, 'encargos', id, 'encargo.json'), path.join(R, `${name}-${id}.json`)); } catch {} }
(async () => {
  let failed = 0; const already = procs(IAS); before = new Set(already.map((p) => p.ProcessId)); log(`antes de empezar: ${show(already) || 'nada'}`);
  const only = process.env.FASES?.trim().split(' ');
  if (only && !only.includes('bienvenida')) six.signIn(HOME);   // es ella la que entra, al acabar
  let row = 0; for (const [name, phase] of Object.entries(phases).filter(([name]) => !only || only.includes(name))) { if (row === 3) { log('tres fases seguidas con fallos: lo dejo'); break; } log(`--- ${name}`); try { await phase(); row = 0; } catch (e) { failed++; row++; log(`✗ ${name}: ${e.stack}`); desktop(`error-${name}-escritorio`); } }
  mock.kill(); log(failed ? `${failed} fases con fallos` : 'todo bien'); process.exit(failed ? 1 : 0);
})();
