// Con la 0.3.99 instalada: sale el aviso, rechaza lo que no va firmado, se actualiza a la 0.4.0 con dos IA trabajando y se vuelve a abrir sola.
// Uso: actualiza-win.js <dirección de la versión buena> <dirección de la tocada>
const { spawn, spawnSync, execFileSync } = require('child_process'); const fs = require('fs'), path = require('path');
const { connect, sleep } = require(process.env.MANDO || './cdp.js');
const [GOOD, BAD] = process.argv.slice(2), VIEJA = '0.3.99', NUEVA = '0.4.0', R = process.env.RESULTADOS, HOME = process.env.USERPROFILE, APP = path.join(process.env.LOCALAPPDATA, 'Unified', 'unified.exe');
const t0 = Date.now(), log = (m) => console.log(`${String(((Date.now() - t0) / 1000).toFixed(1)).padStart(6)} s  ${m}`); let bad = 0; const ok = (c, m) => { log(`${c ? '✓' : '✗'} ${m}`); if (!c) bad++; };
const ps = (script) => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${script}`], { encoding: 'utf8' }).trim();
const desktop = (name) => { try { ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $m=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($m).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size); $m.Save('${R}\\${name}.png')`); } catch (e) { log(`sin captura: ${e.message.slice(0, 160)}`); } };
const list = () => JSON.parse(`[${ps(`Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^(unified|bash|sh|sleep|Unified.*setup|Un_A).*\\.exe$' } | ForEach-Object { $_ | Select-Object ProcessId,ParentProcessId,Name,CommandLine | ConvertTo-Json -Compress }`).split(/\r?\n/).filter(Boolean).join(',')}]`);
const mine = () => list().filter((p) => p.Name === 'unified.exe'), asleep = () => list().filter((p) => p.Name === 'sleep.exe' && /\b71\b/.test(p.CommandLine ?? '')).length;
const installed = () => `${ps(`(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Unified').DisplayVersion`)} / ${ps(`(Get-Item '${APP}').VersionInfo.ProductVersion`)}`;
const sizes = (d) => { try { return fs.readdirSync(d).join(', '); } catch { return '(no existe)'; } };

// Dos IA de mentira, como en las pruebas del motor: un `.cmd` que lanza el guion con el bash de git.
const bin = path.join(HOME, 'ia-de-mentira'), dir = path.join(HOME, 'Documents', 'Tienda de prueba'), data = path.join(HOME, '.unified');
for (const d of [bin, dir, data]) fs.mkdirSync(d, { recursive: true });
const bash = path.resolve(execFileSync('git', ['--exec-path'], { encoding: 'utf8' }).trim(), '..', '..', '..', 'bin', 'bash.exe');
for (const name of ['claude', 'codex']) { fs.copyFileSync(path.join(__dirname, 'ia-de-prueba.sh'), path.join(bin, name)); fs.writeFileSync(path.join(bin, `${name}.cmd`), `@"${bash}" "${path.join(bin, name).replace(/\\/g, '/')}" %*\r\n`); }
fs.writeFileSync(path.join(dir, 'hola.txt'), 'hola\r\n'); for (const a of [['init', '-q', '-b', 'main', '.'], ['add', '-A'], ['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-qm', 'inicial']]) execFileSync('git', a, { cwd: dir });
fs.writeFileSync(path.join(data, 'ajustes.json'), JSON.stringify({ last_project: dir, confirm_plan: false, claude: { program: path.join(bin, 'claude.cmd') }, gpt: { program: path.join(bin, 'codex.cmd') } }));

let port = 9400;
// El navegador que Unified lleva dentro tarda un poco en cerrarse detrás de ella.
const web = () => ps(`(Get-CimInstance Win32_Process | Where-Object { $_.Name -eq 'msedgewebview2.exe' -and $_.CommandLine -like '*dev.unified.desktop*' } | ForEach-Object { "$($_.ProcessId)<$($_.ParentProcessId)" }) -join ' '`);
const launch = async (updates) => {
  for (const end = Date.now() + 20000; web() && Date.now() < end; ) await sleep(250);
  const child = spawn(APP, [], { env: { ...process.env, UNIFIED_UPDATES: updates, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${++port}` }, stdio: 'ignore' }), app = await connect([port, port - 1], R).catch((e) => { log(`   sin ventana. Navegador de dentro: ${web() || 'nada'}`); throw e; });
  app.child = child; app.dialog = () => app.run(`return document.querySelector('dialog[open]')?.innerText ?? ''`);
  app.says = (text, ms) => app.until(`return (document.querySelector('dialog[open]')?.innerText ?? '').includes(${JSON.stringify(text)})`, `«${text}»`, ms).catch(async (e) => { await app.shot('error').catch(() => {}); throw new Error(`${e.message}. En pantalla: ${(await app.run('return document.body.innerText').catch(() => '?')).slice(0, 700)}`); });
  app.press = (text) => app.click('dialog[open] button', text); return app;
};
const close = async (app) => { app.leave(); app.child.kill(); await sleep(2500); };

(async () => {
  let app;
  try {
    log(`instalada: ${installed()}`); fs.rmSync(path.join(HOME, 'Desktop', 'Unified.lnk'), { force: true });   // quien borra el acceso directo no lo quiere de vuelta
    app = await launch(BAD); await app.says('Hay una versión nueva de Unified', 60000); ok(true, 'el aviso sale solo al abrir'); log(`   ${(await app.dialog()).replace(/\s*\n\s*/g, ' / ').slice(0, 330)}`); await sleep(400); await app.shot('u1-aviso'); desktop('u1-escritorio');
    await app.press('Actualizar'); await app.says('Probar otra vez', 90000); log(`   ${(await app.dialog()).replace(/\s*\n\s*/g, ' / ')}`); ok(installed().startsWith(VIEJA) && mine().length === 1, 'un instalador cambiado por el camino no se instala'); await app.shot('u2-tocada'); await close(app);

    app = await launch(GOOD); await app.says('Hay una versión nueva de Unified', 60000); await app.press('Ahora no'); await app.find('.foot button', `Actualizar a la ${NUEVA}`); ok(true, '«Ahora no» lo deja en la barra lateral');
    await app.until(`return [...document.querySelectorAll('.lane .state')].length === 2 && [...document.querySelectorAll('.lane .state')].every((s) => s.textContent.startsWith('Listo'))`, 'las dos listas', 60000);
    await app.click('.targets label', 'Las dos'); await app.run(`const box = document.querySelector('.composer textarea'); Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, arguments[0]); box.dispatchEvent(new Event('input', { bubbles: true }))`, 'claude: echo a medias > a.txt; touch "$here/ya-claude"; sleep 71\ngpt: echo a medias > b.txt; touch "$here/ya-gpt"; sleep 71');
    await sleep(200); await app.click('.composer .primary'); for (let i = 0; i < 300 && !['ya-claude', 'ya-gpt'].every((f) => fs.existsSync(path.join(bin, f))); i++) await sleep(100); await sleep(800); ok(asleep() >= 2, `las dos IA están trabajando (${asleep()})`);
    await app.click('.foot button', 'Actualizar a la'); await app.press('Actualizar'); await app.says('Hay varias IA trabajando'); ok(asleep() >= 2, 'avisa antes de pararlas, y mientras tanto siguen'); await app.shot('u3-trabajando');

    const old = app.child.pid, t = Date.now(); await app.press('Pararlas y actualizar'); app.leave(); const seen = []; let now = [];
    for (let i = 0; Date.now() - t < 120000; i++) { if (i < 14) desktop(`u4-${String(i).padStart(2, '0')}`); const all = list(), line = all.filter((p) => !/^(bash|sh|sleep)/.test(p.Name)).map((p) => `${p.Name} ${p.ProcessId}<${p.ParentProcessId}`).join(' · '); if (seen.at(-1) !== line) { seen.push(line); log(`   a los ${((Date.now() - t) / 1000).toFixed(1)} s: ${line || 'nada'} ${all.filter((p) => !/^(bash|sh|sleep|unified\.exe)/i.test(p.Name)).map((p) => p.CommandLine).join('')}`); } now = all.filter((p) => p.Name === 'unified.exe'); if (now.length && !now.some((p) => p.ProcessId === old)) break; await sleep(150); }
    ok(now.length === 1 && now[0].ProcessId !== old, `se cierra, se instala y se vuelve a abrir sola: ${((Date.now() - t) / 1000).toFixed(1)} s en total`); const version = installed(); ok(version === `${NUEVA} / ${NUEVA}`, `instalada: ${version}`); ok(asleep() === 0, 'no queda ninguna IA suelta');
    await sleep(5000); desktop('u5-reabierta'); ok(mine().length === 1, 'hay una sola'); log(`   en el escritorio: ${sizes(path.join(HOME, 'Desktop'))} · en Temp: ${fs.readdirSync(process.env.TEMP).filter((f) => /unified|tauri|nsis/i.test(f)).join(', ') || 'nada'}`); ok(!fs.existsSync(path.join(HOME, 'Desktop', 'Unified.lnk')), 'no vuelve a poner el acceso directo que se había borrado');
    if (mine().length) { ps(`$null = (Get-Process -Id ${mine()[0].ProcessId}).CloseMainWindow()`); await sleep(2500); } ok(mine().length === 0, 'y se cierra con normalidad');

    app = await launch(GOOD); await app.find('.job button'); await sleep(2500); ok(!(await app.dialog()), 'ya no avisa de nada'); await app.click('.job button'); await app.until(`return [...document.querySelectorAll('.lane')].every((l) => l.innerText.includes('1 archivo'))`, 'lo que llevaban hecho', 20000); ok(true, 'el encargo sigue ahí, con lo que llevaban hecho'); await app.shot('u6-despues');
    await app.click('.foot button', 'Ajustes'); await app.says(`Unified ${NUEVA}`); await sleep(1500); await app.press('Buscar una versión nueva'); await app.says('Ya tienes la última.', 30000); ok(true, 'Ajustes dice la nueva y que es la última'); await app.shot('u7-ajustes'); await close(app);
  } catch (e) { bad++; log(`✗ ${e.stack.slice(0, 1500)}`); desktop('u-error'); }
  for (const p of mine()) spawnSync('taskkill', ['/F', '/T', '/PID', String(p.ProcessId)]);
  console.log(bad ? `con fallos: ${bad}` : 'todo bien'); process.exit(bad ? 1 : 0);
})();
