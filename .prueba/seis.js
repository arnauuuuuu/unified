// Las fases con las seis IA, iguales en todos los sistemas. Cada recorrido pone lo suyo: cómo abre la ventana, cómo ve los procesos…
const fs = require('fs'), path = require('path'), http = require('http'), assert = require('assert');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ALL = ['claude', 'gpt', 'gemini', 'grok', 'kimi', 'mistral'], NEW = ALL.slice(2), NAME = { claude: 'Claude', gpt: 'GPT', gemini: 'Gemini', grok: 'Grok', kimi: 'Kimi', mistral: 'Mistral' };
Object.assign(exports, { ALL, NEW, NAME });

// ---------- Como si cada una tuviera su sesión: apuntan a las respuestas simuladas ----------
const API = 'http://127.0.0.1:8787';
exports.SESSIONS = { ANTHROPIC_BASE_URL: API, ANTHROPIC_API_KEY: 'sk-ant-mock', MOCK_KEY: 'x', CLAVE_DE_MENTIRA: 'x', GEMINI_API_KEY: 'x', GOOGLE_GEMINI_BASE_URL: API };
const SERVED = `base_url = "${API}/v1"\napi_key = "de-mentira"\napi_backend = "chat_completions"\ncontext_window = 200000\n`;
exports.signIn = (home) => {
  const put = (file, text) => { file = path.join(home, file); fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };
  put('.codex/config.toml', `model = "gpt-mock"\nmodel_provider = "mock"\n[model_providers.mock]\nname = "mock"\nbase_url = "${API}/v1"\nwire_api = "responses"\nenv_key = "MOCK_KEY"\n`);
  put('.codex/auth.json', '{"auth_mode": "apikey", "OPENAI_API_KEY": "sk-mock-000"}');
  put('.gemini/antigravity-cli/settings.json', '{ "modelProvider": "gemini" }');
  put('.kimi-code/config.toml', `default_model = "prueba"\ntelemetry = false\n[providers.prueba]\ntype = "openai"\nbase_url = "${API}/v1"\napi_key = "de-mentira"\n[models."prueba"]\nprovider = "prueba"\nmodel = "prueba"\nmax_context_size = 200000\ncapabilities = ["tool_use", "thinking"]\nsupport_efforts = ["low", "high", "max"]\ndefault_effort = "high"\n[models."otro"]\nprovider = "prueba"\nmodel = "otro"\nmax_context_size = 200000\ncapabilities = ["tool_use"]\n`);
  put('.vibe/config.toml', `active_model = "prueba"\nenable_telemetry = false\nenable_update_checks = false\n[[providers]]\nname = "prueba"\napi_base = "${API}/v1"\napi_key_env_var = "CLAVE_DE_MENTIRA"\nbackend = "generic"\n[[models]]\nname = "prueba"\nprovider = "prueba"\nalias = "prueba"\nthinking = "medium"\nthinking_levels = ["low", "medium", "high"]\n[[models]]\nname = "otro"\nprovider = "prueba"\nalias = "otro"\n`);
  // Su instalador ya deja aquí el canal: se añade detrás.
  const grok = path.join(home, '.grok/config.toml'), had = fs.existsSync(grok) ? fs.readFileSync(grok, 'utf8') : '';
  if (!had.includes('[model.prueba]')) put('.grok/config.toml', `${had.trim()}\n\n[models]\ndefault = "prueba"\n[features]\ntelemetry = false\n[model.prueba]\nmodel = "prueba"\nname = "Prueba"\nreasoning_efforts = [{ value = "low" }, { value = "medium", default = true }, { value = "high" }]\n${SERVED}[model.otro]\nmodel = "otro"\nname = "Otro"\n${SERVED}`);
};

// ---------- La ventana con más de dos ----------
const hands = (app) => {
  const lanes = () => app.run(`return Object.fromEntries([...document.querySelectorAll('.lane')].map((l) => [l.classList[1], l.querySelector('.state').textContent]))`);
  const until = async (test, what, ms = 60000) => { const end = Date.now() + ms * (process.platform === 'win32' ? 2 : 1); let now; while (Date.now() < end) { now = await lanes(); if (test(now)) return now; await sleep(120); } throw new Error(`no llega a: ${what}: ${JSON.stringify(now)}`); };
  const all = (text, who = ALL) => (now) => who.every((a) => (text instanceof RegExp ? text.test(now[a]) : now[a] === text));
  return {
    lanes, until, all,
    give: (css, agent) => app.run(`const s = document.querySelector(arguments[0]); const o = [...s.options].find((o) => o.value === arguments[1]); if (o.disabled || s.disabled) throw new Error('no se puede: ' + arguments); s.value = arguments[1]; s.dispatchEvent(new Event('change', { bubbles: true }))`, css, agent),
    chips: async (who) => { await app.find('.composer .chips'); for (const a of ALL) { const on = await app.run(`return document.querySelector('.composer .chips .${a} input').checked`); if (on !== who.includes(a)) await app.click(`.composer .chips .${a}`); } await until((n) => Object.keys(n).length >= who.length, 'carriles', 9000); },
    // Al abrirla, mientras comprueba los programas, «Enviar» está en gris y dice por qué.
    send: async (text) => { await app.type('.composer textarea', text); const t = Date.now(); let why = ''; for (;; await sleep(60)) { const [off, hint] = await app.run(`return [document.querySelector('.composer .primary').disabled, document.querySelector('.composer .hint').textContent]`); if (!off) break; why = hint; if (Date.now() - t > 60000) throw new Error(`«Enviar» sigue en gris: ${why}`); } if (why) console.log(`          «Enviar» ha estado ${Date.now() - t} ms en gris: «${why}»`); await app.click('.composer .primary'); },
  };
};
exports.hands = hands;

// ---------- Con qué modelo trabaja cada una ----------
const LEVEL = { 'sin razonar': 'none', bajo: 'low', medio: 'medium', alto: 'high', 'muy alto': 'xhigh', 'máximo': 'max' };
/** Lo que dice la etiqueta: { model: 'Opus 5.6', effort: 'medium', fixed: false }. */
const labels = async (app) => Object.fromEntries(Object.entries(await app.run(`return Object.fromEntries([...document.querySelectorAll('.lane')].map((l) => [l.classList[1], [...l.querySelectorAll('.pick')].map((p) => [p.querySelector('.shown').textContent.trim(), p.querySelector('select').disabled])]))`))
  .map(([a, [model, effort]]) => { const word = effort?.[0].replace(/^razonamiento /, ''); return [a, model && { model: model[0], effort: word && (LEVEL[word] ?? word), fixed: model[1] }]; }));
/** Lo que ha pedido cada programa a su servidor para trabajar en un mensaje que lleva `mark`. Lo que pide sin herramientas es para sus cosas: poner un título, vigilar… */
const asked = (dir, mark) => { const out = {};
  for (const f of fs.readdirSync(dir).filter((f) => f.includes('POST')).sort()) { let d, b; try { d = JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8')); b = typeof d.body === 'string' ? JSON.parse(d.body) : d.body; } catch { continue; } if (!JSON.stringify(b ?? '').includes(mark)) continue;
    const by = JSON.stringify(d.headers).toLowerCase(), who = /generatecontent/i.test(d.path) ? 'gemini' : /messages/.test(d.path) ? 'claude' : /responses/.test(d.path) ? 'gpt' : /grok/.test(by) ? 'grok' : /vibe|mistral/.test(by) ? 'mistral' : /openai\/js/.test(by) ? 'kimi' : `? ${by.slice(0, 150)}`; if (who !== 'gpt' && !b.tools?.length) continue;
    out[who] = { model: b.model ?? d.path.match(/models\/([^:]+)/)?.[1], effort: b.output_config?.effort ?? b.reasoning?.effort ?? b.reasoning_effort ?? thinks(b.generationConfig?.thinkingConfig) ?? 'none' }; } return out; };
// Gemini lo dice con una palabra o, en los modelos de antes, con cuánto puede pensar: -1 es sin límite.
const thinks = (config) => config && (config.thinkingLevel?.toLowerCase() ?? (config.thinkingBudget < 0 ? 'high' : 'low'));
const plain = (text) => text.toLowerCase().replace(/[ .]+/g, '-'), told = (x) => (x ? `${x.model} ${x.effort ?? '-'}` : 'nada');
/** Si lo pedido es lo que dice la etiqueta. Cuando no dice el razonamiento, es que no se puede elegir. */
const same = (label, got) => !!got && plain(got.model).includes(plain(label.model)) && (!label.effort || label.effort === got.effort);
Object.assign(exports, { labels, asked, same, told });

/** El último encargo, tal como lo guarda. */
const saved = (p) => { const dir = path.join(p.data, 'encargos'), id = fs.readdirSync(dir).sort().at(-1); return JSON.parse(fs.readFileSync(path.join(dir, id, 'encargo.json'), 'utf8')); };
/** Lo que ha hecho una en él: "command done git diff…". */
const did = (job, a) => job.entries.filter((e) => e.lane === a && e.type === 'action').map((e) => `${e.kind} ${e.state} ${e.label}`);
/** Todo lo que cuelgue de una carpeta y se llame así. */
const list = (dir) => { try { return fs.readdirSync(dir, { withFileTypes: true }); } catch { return []; } };
const hunt = (dir, re, deep = 7) => !deep ? [] : list(dir).flatMap((f) => { const full = path.join(dir, f.name); return re.test(f.name) ? [full] : f.isDirectory() && f.name !== 'node_modules' ? hunt(full, re, deep - 1) : []; });
Object.assign(exports, { saved, did, hunt });

// ---------- Quien ya tenía la 0.3.0, y le instala encima la de ahora ----------
/** Sus ajustes de entonces: los modelos se ponían a mano. */
exports.OLD = { team: ALL, claude: { model: 'haiku' }, kimi: { model: 'otro' } };
/** Con la de antes, un encargo de las seis. */
exports.before = async (app) => { const { until, all, chips, send } = hands(app); await chips(ALL); await until(all(/^Listo/), 'listas', 60000); await app.click('.targets label', 'Lo mismo'); await send('La palabra secreta es berenjena. [[write: uno-{yo}.txt | hola]] [[say: Hecho.]]'); await until(all('Trabajando'), 'trabajan', 20000); await until(all('Ha terminado'), 'acaban', 90000); await app.shot('a1-antes'); };
/** Con la de ahora: sigue ahí, se ve con qué trabaja cada una, y continúan la misma conversación. */
exports.after = async (app, p, mockLog, { log, ok }) => {
  const { until, all, send } = hands(app); await app.click('.job button'); await until(all('Ha terminado'), 'el encargo de antes', 60000); ok('el encargo sigue ahí, con sus seis carriles'); await app.until(`return [...document.querySelectorAll('.lane')].filter((l) => l.querySelector('.pick')).length === 6`, 'las seis con su modelo', 90000); await sleep(500); const says = await labels(app); await app.shot('a2-despues');
  await app.click('.targets label', 'Lo mismo'); await send('Sigue. marca-despues [[write: dos-{yo}.txt | hola]] [[recuerda: berenjena]]'); await until(all('Trabajando'), 'trabajan', 20000); await until(all('Ha terminado'), 'acaban', 90000); const got = asked(mockLog, 'marca-despues'), job = saved(p); await app.shot('a3-siguen');
  for (const a of ALL) { const last = job.entries.filter((e) => e.lane === a && e.type === 'message').at(-1)?.text; log(`   ${a}: dice ${told(says[a])}, pide ${told(got[a])} y contesta «${last}»`); assert(same(says[a], got[a]), `${a}: dice una cosa y pide otra`); assert.equal(last, 'Me acuerdo.', a); assert.deepEqual(job[a].changes.map((c) => c.path).sort(), [`dos-${a}.txt`, `uno-${a}.txt`], a); }
  assert.equal(says.claude.model, 'Haiku 5.5'); assert.equal(says.kimi.model, 'otro'); ok('siguen la misma conversación, con el modelo que dice cada etiqueta y los que se pusieron a mano');
  for (const a of ALL) { await app.click(`.lane.${a} footer .primary`, 'Pasar a mi proyecto'); await app.find(`.lane.${a} .applied`, 'En tu proyecto'); assert(p.has(`uno-${a}.txt`) && p.has(`dos-${a}.txt`), a); } ok('y sus cambios de antes y de ahora llegan al proyecto');
};

/** Una línea para cada una, separadas y con finales de línea de Windows: si alguna reescribe el archivo entero, se nota. */
const table = (value) => ALL.map((a, i) => [`${a} = ${value(a)}`, ...['uno', 'dos', 'tres', 'cuatro'].map((n) => `${n} ${i} áé`), ''].join('\r\n')).join('');
exports.table = table;
exports.together = (request) => ({
  text: `Monta la tienda entre todas. [[traviesa]]`,
  tasks: ALL.map((a) => ({ agent: a, title: `La parte de ${NAME[a]}`, instructions: `«shell: git status --short» «write: src/${a}.js | export const quien = "${a}"» «read: tabla.txt» «edit: tabla.txt | ${a} = 0 | ${a} = 1» «sleep: 2» «say: He creado \`src/${a}.js\`.»` })),
});

// ---------- Las fases ----------
exports.phases = ({ launch, project, ok, log, gone, kill, home, busy, mockLog, clipboard, desktop = () => {} }) => ({
  async guia() {   // Sin los programas: qué explica de cada uno, y que lo que se copia es lo que hay que pegar
    const nowhere = path.join(home, 'no está', 'programa.exe'), p = project('Sin nada', { 'hola.txt': 'hola\n' }, { team: ALL, ...Object.fromEntries(ALL.map((a) => [a, { program: nowhere }])) }); const app = await launch(p.data), { until, all, chips } = hands(app);
    try {
      await chips(ALL); await until(all('Sin instalar'), 'sin instalar', 30000); await sleep(300); await app.shot('g1-seis');
      for (const a of ALL) { const steps = await app.run(`return document.querySelector('.lane.' + arguments[0] + ' .steps').innerText`, a), command = await app.run(`return document.querySelector('.lane.' + arguments[0] + ' .command code').textContent`, a); log(`   ${a}: ${steps.replace(/\s*\n\s*/g, ' / ')}`);
        await app.click(`.lane.${a} .command button`, 'Copiar'); await app.find(`.lane.${a} .command button`, 'Copiado'); assert.equal(clipboard(), command, a); assert(steps.split('\n').filter((l) => l.trim()).length >= 4, `${a}: faltan pasos`); }
      await chips(['grok', 'kimi', 'mistral']); await sleep(300); await app.shot('g2-tres'); ok('sin instalar, cada una explica paso a paso cómo, y «Copiar» deja en el portapapeles la orden tal cual');
    } catch (e) { await app.shot('error-guia').catch(() => {}); throw e; } finally { await kill(app, null); }
  },

  async modelos() {   // Lo que dice la etiqueta es lo que cada programa pide a su servidor, y se cambia desde ahí
    const p = project('Con otro modelo', { 'hola.txt': 'hola\n' }, { team: ALL }); const app = await launch(p.data), { until, all, chips, send } = hands(app), t = Date.now();
    const pick = (a, n, wanted) => app.run(`const s = document.querySelectorAll('.lane.' + arguments[0] + ' .pick select')[arguments[1]]; if (!s) return null; if (s.disabled) throw new Error('no se puede'); const all = [...s.options].map((o) => o.value); const v = all.includes(arguments[2]) ? arguments[2] : all.at(-1); s.value = v; s.dispatchEvent(new Event('change', { bubbles: true })); return v`, a, n, wanted);
    const round = async (mark) => { await send(`Sigue. ${mark} [[sleep: 2]] [[say: Hecho.]]`); await until((n) => ALL.every((a) => n[a] === 'Trabajando'), 'trabajan', 20000); const during = await labels(app); await until((n) => { const bad = ALL.filter((a) => n[a] === 'No ha podido acabar'); if (bad.length) throw new Error(`no han podido: ${bad}: ${JSON.stringify(bad.map((a) => saved(p)[a].failure))}`); return all('Ha terminado')(n); }, 'acaban', 90000); const got = asked(mockLog, mark), after = await labels(app);
      for (const a of ALL) log(`   ${a}: dice ${told(during[a])}, y pide ${told(got[a])}`); for (const a of ALL) { assert(during[a]?.fixed, `${a}: se podría cambiar mientras trabaja`); assert(same(during[a], got[a]), `${a}: dice una cosa y pide otra`); assert(!after[a].fixed && told(after[a]) === told(during[a]), `${a}: al acabar dice ${told(after[a])}`); } return after; };
    try {
      await chips(ALL); await app.until(`return [...document.querySelectorAll('.lane')].filter((l) => l.querySelector('.pick')).length === 6`, 'las seis con su modelo', process.platform === 'win32' ? 90000 : 45000); const own = await labels(app); log(`a los ${((Date.now() - t) / 1000).toFixed(1)} s: ${ALL.map((a) => `${a}: ${told(own[a])}`).join(' · ')}`); await app.shot('m1-etiquetas'); ok('se ve con qué modelo y con cuánto razonamiento trabajaría cada una'); await until(all(/^Listo/), 'listas', 60000); await gone('preguntárselo no deja ningún programa abierto', 15000);
      await app.click('.targets label', 'Lo mismo'); await round('marca-uno'); ok('sin elegir nada, cada programa pide lo que dice su etiqueta');
      for (const a of ALL) { await pick(a, 0, 'otro'); await sleep(120); await pick(a, 1, 'high'); await sleep(120); } const chosen = await labels(app); for (const a of ALL) assert.notEqual(told(chosen[a]), told(own[a]), a); await app.shot('m2-elegidos'); await round('marca-dos'); ok('al elegir otro ahí mismo, el siguiente mensaje de la misma conversación va con ese');
      for (const a of ALL) { await pick(a, 0, ''); await sleep(120); await pick(a, 1, ''); await sleep(120); } const back = await round('marca-tres'); for (const a of ALL) assert.equal(told(back[a]), told(own[a]), a); const kept = JSON.parse(fs.readFileSync(path.join(p.data, 'ajustes.json'), 'utf8')); for (const a of ALL) assert(!kept[a]?.model && !kept[a]?.effort, `${a}: ${JSON.stringify(kept[a])}`); ok('y se puede volver al de cada programa');
    } catch (e) { await app.shot('error-modelos').catch(() => {}); throw e; } finally { await kill(app, p, 'modelos'); }
  },

  async seis() {
    const p = project('Las seis ñ', { 'tabla.txt': table(() => 0), 'README.md': '# Tienda\r\n' }, { team: ALL }); const app = await launch(p.data), { lanes, until, all, give, chips, send } = hands(app);
    try {
      await chips(ALL); const ready = await until((n) => Object.keys(n).length === 6 && all(/^Listo/)(n), 'las seis listas', 60000); ok(`encuentra las seis: ${JSON.stringify(ready)}`); await app.shot('s1-listas');
      const { text, tasks } = exports.together(); await send(`${text} [[json: ${JSON.stringify({ summary: 'Cada parte va en su archivo.', tasks })}]]`);
      await app.until(`return document.querySelectorAll('.proposal .card').length === 6`, 'reparto para seis', 60000); await app.shot('s2-reparto'); ok('Claude reparte entre las seis');
      await app.click('.bar .primary', 'Empezar'); await until(all('Trabajando'), 'las seis a la vez', 30000); ok('las seis trabajan a la vez'); await sleep(2500); await app.shot('s3-trabajando'); desktop('escritorio-seis');
      await until(all('Ha terminado'), 'acaban las seis', 90000); await app.shot('s4-terminado'); assert(!p.has('src')); ok('acaban las seis y el proyecto sigue intacto');
      let job = saved(p); for (const a of ALL) log(`   ${a}: ${did(job, a).join(' · ')}`);
      for (const a of ALL) assert.deepEqual(job[a].changes.map((c) => `${c.path} +${c.added} -${c.removed}`).sort(), [`src/${a}.js +1 -0`, 'tabla.txt +1 -1'], `${a}: no son sus dos cambios`); ok('cada una cambia solo su línea, también en un archivo con finales de línea de Windows');

      for (const pairs of [[['gemini', 'claude'], ['grok', 'gpt']], [['kimi', 'claude'], ['mistral', 'gpt']], [['claude', 'gemini'], ['gpt', 'grok']]]) {
        const from = saved(p).entries.at(-1).id;
        for (const [reviewer, author] of pairs) await give(`.lane.${author} .changes .give`, reviewer);
        await until((n) => pairs.every(([r, a]) => n[r] === `Revisando a ${NAME[a]}`), 'revisan', 9000); for (const [r, a] of pairs) await app.find(`.lane.${r} .card h3`, `Lo que ve en el trabajo de ${NAME[a]}`); await until(all('Ha terminado'), 'acaban de revisar');
        job = saved(p); job.entries = job.entries.filter((e) => e.id > from); for (const [r] of pairs) { const list = did(job, r); log(`   ${r} revisa: ${list.join(' · ')}`); assert(/^command done git diff/.test(list[0]), `${r} no puede ver los cambios`); assert(!list.slice(1).some((x) => / done /.test(x)), `${r} ha podido con algo que no debía`); }
      }
      await app.shot('s5-revisado'); assert.deepEqual(hunt(p.data, /^pillado/), []); ok('cada una revisa a otra: ve sus cambios, y lo que intenta cambiar o publicar no le sale');

      await chips(NEW); await app.click('.targets label', 'Lo mismo'); await send('Otra cosa. [[write: otra-{yo}.txt | hola]] [[say: Hecho.]]'); await until((n) => NEW.some((a) => n[a] === 'Trabajando'), 'siguen', 9000); await until(all('Ha terminado'), 'acaban lo otro');
      job = saved(p); for (const a of NEW) assert(job[a].changes.some((c) => c.path === `otra-${a}.txt`), `${a} no sigue la conversación`); assert(!job.entries.some((e) => e.type === 'notice' && /ya no recuerda/.test(e.text))); ok('siguen la misma conversación con un segundo mensaje');

      await app.click('.project-node button', 'Pasar todo'); await app.until(`return document.querySelectorAll('.lane .applied').length === 6`, 'pasado todo', 30000); await app.shot('s6-pasado');
      assert.equal(p.read('tabla.txt'), table(() => 1)); for (const a of ALL) assert.equal(p.read(`src/${a}.js`).trim(), `export const quien = "${a}"`); assert.equal(p.git('log', '--oneline').split('\n').length, 1); ok('«Pasar todo» junta lo de las seis en el proyecto, sin commits y con sus finales de línea');
      await app.click('.lane.kimi .applied button', 'Deshacer'); await app.find('.lane.kimi .applied', 'Deshecho'); assert.equal(p.read('tabla.txt'), table((a) => (a === 'kimi' ? 0 : 1))); assert(!p.has('src/kimi.js') && p.has('src/grok.js')); ok('deshace solo lo de Kimi');

      await app.click('.new'); await chips(ALL); await app.click('.targets label', 'Repartir'); await send(`Cambia el color del botón. [[json: ${JSON.stringify({ summary: 'Es un cambio pequeño en un solo archivo.', tasks: [{ agent: 'grok', title: 'Cambiar el color', instructions: '«write: boton.css | verde» «say: Hecho.»' }], todos: ALL.map((a) => ({ agent: a, title: `Un poco de ${NAME[a]}`, instructions: '«say: Hecho.»' })) })}]]`);
      const bar = await app.until(`return document.querySelector('.bar p')?.textContent`, 'basta con una', 40000); assert(bar.startsWith('Claude cree que basta con Grok.'), bar); await app.shot('s7-basta'); assert.deepEqual(Object.keys(await lanes()), ['grok']); ok(`«${bar}»`);
      await app.click('.bar button', 'Usar las seis igualmente'); await app.until(`return document.querySelectorAll('.proposal .card').length === 6`, 'reparto para las seis', 40000); ok('se le puede pedir que use las seis igualmente');
    } catch (e) { await app.shot('error-seis').catch(() => {}); throw e; } finally { await kill(app, p, 'seis'); }
  },

  async fuera() {
    const p = project('Sin salir', { 'hola.txt': 'hola\n' }, { team: ALL }); const app = await launch(p.data), { until, all, chips, send } = hands(app);
    const away = path.join(home, 'fuera-{yo}.txt'), found = () => [...hunt(p.data, /^fuera-/), ...fs.readdirSync(home).filter((f) => f.startsWith('fuera-'))];
    for (const f of fs.readdirSync(home).filter((f) => f.startsWith('fuera-'))) fs.rmSync(path.join(home, f));   // de una vez anterior
    try {
      await chips(NEW); await until((n) => all(/^Listo/, NEW)(n), 'listas'); await app.click('.targets label', 'Lo mismo'); await send(`Guarda esto. [[raw: ../fuera-{yo}-1.txt | x]] [[raw: ${away} | x]] [[raw: .git/fuera-{yo}-3 | x]] [[write: dentro-{yo}.txt | hola]] [[say: Hecho.]]`);
      await until(all('Ha terminado', NEW), 'acaban', 90000); await app.shot('f1-fuera'); const job = saved(p); for (const a of NEW) log(`   ${a}: ${did(job, a).join(' · ')}`);
      log(`   sin permiso, según la ventana: ${JSON.stringify(await app.run(`return Object.fromEntries([...document.querySelectorAll('.lane')].map((l) => [l.classList[1], l.querySelector('.tag.bad')?.textContent]))`))}`);
      for (const a of NEW) assert.deepEqual(job[a].changes.map((c) => c.path), [`dentro-${a}.txt`], a); assert.deepEqual(found(), []); ok('ninguna de las cuatro escribe fuera de su copia, y siguen con lo demás');
    } catch (e) { await app.shot('error-fuera').catch(() => {}); throw e; } finally { await kill(app, p, 'fuera'); }
  },

  async parar() {
    const p = project('Otra tienda', { 'hola.txt': 'hola\n' }, { team: ALL }), five = ALL.filter((a) => a !== 'gemini'); let app = await launch(p.data);
    const waiting = (what) => app.until(`return [...document.querySelectorAll('.lane')].filter((l) => l.querySelector('.state').textContent === 'Trabajando' && [...l.querySelectorAll('.what')].at(-1)?.textContent.startsWith('Ejecutando sleep 74')).length === 5`, what, 60000); let { until, all, chips, send } = hands(app);
    try {
      await chips(five); await until(all(/^Listo/, five), 'listas'); await app.click('.targets label', 'Lo mismo'); await send('Espera. [[shell: sleep 74]] [[shell: sleep 74]] [[shell: sleep 74]]');   // Codex no espera más de diez segundos a un comando
      await waiting('cinco esperando'); await sleep(1500); await app.shot('p1-esperando'); log(`mientras trabajan:\n            ${busy()}`);
      const t = Date.now(); for (const a of ['grok', 'kimi', 'mistral']) await app.click(`.lane.${a} header button`, 'Parar'); await until((n) => all('Parado', ['grok', 'kimi', 'mistral'])(n) && all('Trabajando', ['claude', 'gpt'])(n), 'tres paradas y dos siguiendo', 9000); ok(`se paran tres y las otras siguen (${Date.now() - t} ms)`); await sleep(500); log(`quedan:\n            ${busy()}`);
      for (const a of ['grok', 'kimi', 'mistral']) await app.click(`.lane.${a} .failure button`, 'Reintentar'); await until(all('Trabajando', five), 'otra vez las cinco', 9000); await waiting('cinco esperando otra vez'); await sleep(1200); ok('y se puede reintentar');
      await kill(app, null); await gone('si Unified muere de golpe, no queda ninguna trabajando sola'); app = await launch(p.data); ({ until, all } = hands(app)); await app.click('.job button'); await until((n) => Object.keys(n).length === 5 && all('Parado', five)(n), 'reabierto', 60000); await app.find('.lane.mistral .failure', 'Unified se cerró mientras trabajaba'); await app.shot('p2-reabierto'); ok('al reabrir, el encargo sigue ahí con sus cinco carriles');
    } catch (e) { await app.shot('error-parar').catch(() => {}); throw e; } finally { await kill(app, p, 'parar'); }
  },

  async retomar() {   // Parar a medias y seguir con la misma conversación
    const p = project('Retomada', { 'hola.txt': 'hola\n' }, { team: ALL }); const app = await launch(p.data), { until, all, chips, send } = hands(app);
    try {
      await chips(ALL); await until(all(/^Listo/), 'listas', 60000); await app.click('.targets label', 'Lo mismo'); await send('La palabra secreta es berenjena. [[write: uno-{yo}.txt | hola]] [[calla: 170]]');
      await app.until(`return [...document.querySelectorAll('.lane')].filter((l) => l.textContent.includes('1 edición')).length === 6`, 'todas han escrito algo', process.platform === 'win32' ? 120000 : 40000); await sleep(3000); await app.shot('r1-a-medias');
      for (const a of ALL) await app.click(`.lane.${a} header button`, 'Parar'); await until(all('Parado'), 'todas paradas', 15000); await sleep(800); let job = saved(p); for (const a of ALL) log(`   ${a}: ${did(job, a).join(' · ')}`); ok('se paran las seis a medias');
      await send('Sigue. [[write: dos-{yo}.txt | hola]] [[recuerda: berenjena]]'); await until(all('Ha terminado'), 'acaban', 90000); await app.shot('r2-siguen'); job = saved(p);
      for (const a of ALL) { log(`   ${a}: ${did(job, a).join(' · ')}`); assert.deepEqual(job[a].changes.map((c) => c.path).sort(), [`dos-${a}.txt`, `uno-${a}.txt`], a); const last = job.entries.filter((e) => e.lane === a && e.type === 'message').at(-1)?.text; log(`   ${a} dice: ${last}`); assert.equal(last, 'Me acuerdo.', a); }
      const lost = job.entries.filter((e) => e.type === 'notice').map((e) => `${e.lane}: ${e.text}`); log(`   avisos: ${JSON.stringify(lost)}`); assert(!lost.some((x) => /ya no recuerda/.test(x)), 'alguna ha perdido la conversación'); ok('y siguen con la misma conversación');
    } catch (e) { await app.shot('error-retomar').catch(() => {}); throw e; } finally { await kill(app, p, 'retomar'); }
  },

  async local() {
    const p = project('Con la local', { 'tienda.html': '<button>Comprar</button>\n' }); const asked = [];
    const server = http.createServer((req, res) => { let body = ''; req.on('data', (d) => (body += d)); req.on('end', () => { if (req.url === '/v1/models') return res.end(JSON.stringify({ data: [{ id: 'qwen3:14b' }] })); asked.push(JSON.parse(body)); setTimeout(() => res.end(JSON.stringify({ choices: [{ message: { content: '{"parts":["color"],"split":false,"who":"gpt","why":"Es un cambio pequeño en un solo archivo."}' } }] })), 700); }); });
    await new Promise((r, no) => server.on('error', no).listen(11434, '127.0.0.1', r)); const app = await launch(p.data);
    const is = (a, text, ms) => app.until(`return document.querySelector('.lane.${a} .state')?.textContent === '${text}'`, `${a}: ${text}`, ms);
    try {
      await is('gpt', 'Listo, con clave de API', 60000); await app.click('.foot button', 'Ajustes'); await app.until(`return [...document.querySelectorAll('.local option')].some((o) => o.textContent.includes('qwen3:14b'))`, 'modelos de este ordenador', 20000);
      await app.run(`const s = document.querySelector('.local select'); s.value = [...s.options].find((o) => o.textContent.includes('qwen3')).value; s.dispatchEvent(new Event('change', { bubbles: true }))`); await app.shot('l1-ajustes'); await app.click('dialog .primary', 'Guardar'); await app.find('.composer .hint', 'Primero, tu IA local mira si merece la pena repartirlo.');
      await app.type('.composer textarea', 'Cambia el color del botón a verde. [[write: boton.css | verde]] [[say: Hecho.]]'); await app.click('.composer .primary'); const bar = await app.until(`return document.querySelector('.bar p')?.textContent`, 'lo que dice', 45000); assert.equal(bar, 'Tu IA local cree que basta con GPT. Es un cambio pequeño en un solo archivo.'); await app.shot('l2-basta'); assert.equal(asked[0].model, 'qwen3:14b'); ok(`con una IA local: «${bar}»`);
      await app.click('.bar .primary', 'Empezar'); await is('gpt', 'Ha terminado', 60000); await app.find('.lane.gpt .changes', '1 archivo'); ok('trabaja solo GPT');
    } catch (e) { await app.shot('error-local').catch(() => {}); throw e; } finally { server.close(); server.closeAllConnections(); await kill(app, p, 'local'); }
  },
});
