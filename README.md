# Unified

Tus IA trabajando a la vez en el mismo proyecto, desde una sola ventana y en tu ordenador. Cada una en lo que se le da mejor, con tus cuentas y las que tú elijas: Claude, GPT, Gemini, Grok, Kimi y Mistral.

![Claude y GPT trabajando a la vez en una tienda de ejemplo](docs/trabajando.png)

## Qué puedes hacer

- **Elegir con cuántas trabajas.** De serie están Claude y GPT, y las demás se activan en Ajustes. Con más de dos, en cada encargo marcas cuáles quieres.
- **Ver y cambiar el modelo de cada una.** Al lado de su nombre pone con qué modelo trabaja y cuánto razona, y ahí mismo eliges otro.
- **Repartir un encargo.** Escribes lo que quieres. Una de ellas mira el proyecto y propone quién hace qué, según los puntos fuertes de cada una. Lo retocas si hace falta y empiezan a la vez.
- **Saber cuándo sobran.** Si para algo basta con una, Unified te lo dice, con el motivo. Puedes hacerle caso o ponerlas a trabajar igualmente.
- **Pedir lo mismo a varias** y quedarte con la versión que más te guste.
- **Hablar solo con una**, dentro del mismo encargo.
- **Que una revise a otra** y le pase lo que encuentre para que lo corrija.
- **Pasarle el trabajo a otra** cuando a una se le acaba el uso.

![Cuatro de seis IA trabajando en el mismo encargo](docs/varias.png)

Tu proyecto no cambia hasta que tú lo dices. Cada IA trabaja en su propia copia: ves sus cambios archivo por archivo, los pasas a tu proyecto con un botón y los puedes deshacer. Unified no hace commits ni cambia de rama.

![El reparto propuesto, a la espera de tu visto bueno](docs/plan.png)

## Instalarla

Descarga el instalador de tu sistema:

- **Windows 10 y 11:** [Unified-windows.exe](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-windows.exe). No pide permisos de administrador. Como no lleva un certificado de los que Windows conoce, avisa de que ha protegido tu PC: pulsa «Más información» y «Ejecutar de todas formas».
- **Mac** (macOS 13 o posterior, con chip de Apple o Intel): [Unified-mac.dmg](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-mac.dmg). Arrastra Unified a Aplicaciones y ábrela. La primera vez macOS no te deja: cierra el aviso sin tirarla a la papelera, ve a Ajustes del Sistema → Privacidad y seguridad y pulsa «Abrir igualmente».
- **Linux** (de 64 bits, x86): [Unified-linux.deb](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-linux.deb) en Ubuntu, desde 24.04, y en Debian, desde 12; [Unified-linux.rpm](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-linux.rpm) en Fedora. Descárgalo, abre la terminal y pega la orden que te toque. Después, Unified está en el menú de aplicaciones.

Ubuntu y Debian:

```bash
sudo apt install "$(xdg-user-dir DOWNLOAD)"/Unified-linux.deb
```

Fedora:

```bash
sudo dnf install "$(xdg-user-dir DOWNLOAD)"/Unified-linux.rpm
```

Esto es solo la primera vez. Cuando haya [una versión nueva](NOVEDADES.md), Unified te lo dice al abrirse: pulsas «Actualizar», la instala y se vuelve a abrir. En Linux, tu sistema te pide la contraseña. En Mac, puede que te vuelva a preguntar si dejas que Unified entre en tus carpetas: sin un certificado de Apple, la toma por una app nueva.

Unified necesita [git](https://git-scm.com) 2.38 o posterior (en Mac, `xcode-select --install`; en Linux se instala con ella) y el programa oficial de cada IA que quieras usar, con la sesión iniciada. Si falta algo, la propia ventana te lleva paso a paso: qué abrir, qué comando copiar y qué te va a preguntar cada programa.

| IA | Programa | Con qué cuenta |
|---|---|---|
| Claude | [Claude Code](https://code.claude.com/docs/en/setup) | La de Claude, [de pago](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan) |
| GPT | [Codex](https://learn.chatgpt.com/docs/codex/cli) | La de [ChatGPT](https://learn.chatgpt.com/docs/auth.md) |
| Gemini | [Antigravity CLI](https://antigravity.google/docs/cli) | La de [Google](https://antigravity.google/docs/plans) |
| Grok | [Grok Build](https://docs.x.ai/build/overview) | La de [Grok](https://docs.x.ai/x-subscription/usage-limits) |
| Kimi | [Kimi Code](https://www.kimi.com/code/docs/en/) | La de Kimi, [desde el plan Plus](https://www.kimi.com/code/docs/en/kimi-code/membership.html) |
| Mistral | [Mistral Vibe](https://docs.mistral.ai/vibe/code/cli) | La de Mistral, [también la gratuita](https://mistral.ai/pricing), con menos uso |

En Windows, además:

- Los programas tienen que estar en Windows. Los que tengas dentro de WSL no los ve.
- Si usas GPT, abre `codex` una vez en la terminal y acepta la [protección que te propone](https://learn.chatgpt.com/docs/windows/windows-sandbox). Mientras no elijas ninguna, Unified usa la que no necesita permisos de administrador, que corta peor el acceso a internet.
- Si Windows bloquea Unified sin dejarte seguir, es el [Control Inteligente de Aplicaciones](https://support.microsoft.com/es-es/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions), que no admite excepciones: solo deja pasar programas firmados o muy conocidos.

En Ubuntu 24.04, GPT no puede hacer nada hasta que le des [un permiso](https://learn.chatgpt.com/docs/sandboxing). Si te pasa, la ventana te da la orden que lo arregla. Es una sola vez.

## Cómo funciona

**Los programas oficiales.** Unified maneja el programa de cada IA tal como lo instalas, con tu sesión y tu configuración (`CLAUDE.md`, `AGENTS.md`, servidores MCP…). No ve ni guarda credenciales. Con Gemini, Grok, Kimi y Mistral habla por [ACP](https://agentclientprotocol.com), que es como los usan los editores.

**El modelo.** Si no eliges ninguno, cada programa trabaja con el que tengas puesto en él. Unified se lo pregunta sin gastar uso, y te lo enseña. Lo que cambies en la ventana vale desde el siguiente mensaje y solo en Unified: tus programas se quedan como estaban.

**Las copias.** Cuando empieza un encargo, cada IA recibe una copia de tu proyecto tal como está, con lo que aún no tenga commit. Las copias salen de un repositorio git aparte, así que tu `.git` solo se lee, y también funciona en carpetas sin git. Cuando pasas los cambios a tu proyecto se fusionan con lo que hayas tocado tú mientras tanto. Si algo choca no se toca nada, y puedes pedirle a la IA que lo resuelva.

**Los permisos.** Para repartir y para revisar solo pueden leer. Para trabajar editan su copia y ejecutan comandos sin preguntarte, y no todas se protegen igual:

| IA | Escribir archivos fuera de su copia | Ejecutar comandos |
|---|---|---|
| Claude | Lo juzga [su revisión automática](https://code.claude.com/docs/en/permission-modes) | Los juzga su revisión |
| GPT | No puede, salvo que lo apruebe [su revisión automática](https://learn.chatgpt.com/docs/agent-approvals-security) | En una zona protegida |
| Gemini | Con su [modo automático](https://antigravity.google/docs/permissions), puede si lo considera seguro. Sin él, lo para Unified | Con ese modo, en una [zona protegida](https://antigravity.google/docs/sandbox). Sin él, solo los que miran sin cambiar nada |
| Grok | Lo para Unified | Los juzga su revisión |
| Kimi | Lo para Unified | Nadie los revisa: solo se paran los que su programa da por peligrosos |
| Mistral | Lo juzga [su revisión automática](https://docs.mistral.ai/vibe/code/safety-approvals-permissions) | Los juzga su revisión |

Leer sí pueden, también fuera de su copia, según lo que deje el programa de cada una. Todo esto reduce el riesgo, no lo elimina: los comandos se ejecutan en tu ordenador. En Windows, el modo automático de Gemini necesita Windows 11 al día.

**El uso.** Cada una gasta del límite de tu plan, igual que en la terminal. Cuantas más trabajen, más gastas, porque cada una lee el proyecto por su cuenta. Si una va con clave de API, que se paga aparte, la ventana lo avisa.

**Las versiones nuevas.** Al abrirse, y cada seis horas si la dejas abierta, Unified pregunta a GitHub si hay otra. Es lo único que consulta por su cuenta en internet; lo demás lo hacen los programas de cada IA. Solo instala versiones con la firma de este repositorio.

**Cuántas hacen falta.** Lo dice quien propone el reparto, después de mirar el proyecto. Si prefieres no gastar uso ni en eso, puede decirlo antes una IA pequeña en tu ordenador.

## Ajustes

Desde la ventana puedes cambiar qué IA usas, qué se le da mejor a cada una (es lo que se lee para repartir), el modelo y cuánto razona, quién propone el reparto y si quieres verlo antes de empezar.

**Para trabajar con modelos locales**, abre Ajustes → Tus IA. Activa Local 1 o Local 2, o pulsa «+ Añadir IA local» para crear más. Elige un modelo por puesto y guarda. Puedes desmarcar los que no utilices y combinarlos con las seis IA de terminal. El número de modelos simultáneos depende de la memoria disponible y de cómo gestione las solicitudes el servidor.

Unified busca Ollama en el puerto 11434 y LM Studio en el 1234. Puedes escribir otra dirección de localhost, por ejemplo `http://127.0.0.1:8080` para llama.cpp. El servidor debe ofrecer `/v1/models` y `/v1/chat/completions` sin clave. En el puerto 11434 se intenta primero `/api/chat` con `keep_alive` de diez minutos. Ollama decide qué cabe en RAM o VRAM. Los demás servidores gestionan su propia caché. Si el servidor delega en la nube o compartes el encargo con una IA remota, los datos pueden salir del PC.

Elige un modelo que siga instrucciones JSON. Unified muestra el texto a medida que llega si el servidor lo permite. Cada IA puede buscar rutas, leer archivos de texto (hasta 48 000 bytes por turno), crear archivos y reemplazar los que ha leído en su copia. Se priorizan las rutas relacionadas con la petición y se incluyen hasta seis intervenciones recientes abreviadas. Hay hasta ocho rondas por turno. Comprueba las diferencias antes de pasar cambios al proyecto, especialmente con modelos pequeños.

**Comandos y pruebas locales.** Cada ejecución requiere tu autorización en la ventana de Unified. Revisa la carpeta, el programa y sus argumentos. Los comandos se inician en la copia con tus permisos de usuario y pueden acceder a la red, ejecutar código del proyecto y afectar a otros archivos del equipo. El modelo recibe los últimos 4096 bytes de cada salida, que podrían contener datos privados. Si tienes dudas, pulsa Denegar. El límite por comando es de dos minutos. Las revisiones y el reparto no permiten comandos ni ediciones.

**Respuestas progresivas.** Unified muestra los fragmentos de texto en cuanto llegan y agrupa las actualizaciones siguientes en intervalos de 100 ms. Para trabajar con Claude Code (desde 2.1) y Codex (desde 0.172), intenta usar el modo interactivo. Si la conexión inicial no es compatible, usa la ejecución habitual. Las revisiones y el reparto mantienen su ejecución independiente.

Después de una respuesta sin herramientas, Unified conserva hasta dos procesos durante dos minutos de inactividad. Cada uno es exclusivo de su encargo, IA, sesión, carpeta, programa y configuración de modelo. Si usas herramientas o cambias de configuración, la siguiente respuesta puede necesitar un nuevo arranque. Cierra Unified para terminar todos los procesos antes de cambiar de cuenta en la terminal.

**Para medir la espera**, abre Unified desde la terminal con la variable de entorno `UNIFIED_TIMINGS=1`. Los tiempos son acumulados desde que empieza el trabajo de cada IA e incluyen la preparación de la copia, la primera acción o texto y el final de la respuesta. El asesoramiento previo y la integración posterior quedan fuera.

**El asesor local de reparto** es opcional e independiente. Con [Ollama](https://ollama.com) o [LM Studio](https://lmstudio.ai) abierto y algún modelo descargado, en «Si merece la pena repartir, lo dice» eliges cuál. Solo lee tu encargo y los nombres de los archivos, y contesta si conviene repartirlo o basta con una. Si no contesta en dos minutos, lo decide quien reparte.

Van bien los de 12 a 14 mil millones de parámetros (14B). He probado [qwen3:14b](https://ollama.com/library/qwen3:14b) y [gemma4:12b](https://ollama.com/library/gemma4:12b) con doce encargos, y los dos aciertan en todos. Sin tarjeta gráfica tardan uno o dos minutos, y a veces no llegan a tiempo. Para descargar el primero en Ollama, que ocupa 9,3 GB:

```bash
ollama pull qwen3:14b
```

Si está en otro ordenador de casa, pulsa «Está en otro ordenador» y pon su dirección. Ollama solo acepta conexiones de fuera [si se lo dices](https://docs.ollama.com/faq).

Lo que git ignora no se copia, salvo lo que digas ahí. De serie se copian `.env`, `.env.local` y `.claude/settings.local.json`, y se comparten `node_modules` y `.venv` en vez de duplicarse.

Todo se guarda en `~/.unified`: los ajustes, los encargos y las copias. Con la variable `UNIFIED_HOME` puedes usar otra carpeta.

## Estado

La versión 0.4.0 avisa cuando hay otra y se actualiza sola.

Está probada con las seis a la vez, y también actualizándose, en Windows (Server 2025, con la misma base que Windows 11), en Mac con chip de Apple y con Intel (macOS 26 y 15), en Ubuntu 26.04 y 24.04, en Debian 13 y 12 y en Fedora 44.

Las pruebas son con los programas de verdad y respuestas simuladas: Claude Code 2.1.357, Codex 0.180.0, Antigravity CLI 1.6.3, Grok Build 2.0.25, Kimi Code 2.11.0 y Mistral Vibe 3.2.9. La IA local, con Ollama. Sin probar todavía: cuentas de verdad, el modo automático de Gemini, LM Studio, Windows 10, tarjetas NVIDIA en Linux y actualizarse en un Mac con la protección de integridad del sistema puesta, que es lo normal: los de las pruebas la llevan quitada.

Lo que conviene saber:

- Para un encargo normal, dos o tres IA son de sobra. Con más hay más cambios que juntar, y es más fácil que choquen.
- Lo que una IA cambie en archivos que git ignora, como `.env`, se queda en su copia. Se le pide que te diga qué tienes que poner tú.
- `node_modules` y `.venv` son los mismos en tu proyecto y en las copias: si una IA instala o quita paquetes, también cambian en el tuyo.
- Si tu proyecto tiene submódulos de git, en las copias están vacíos.
- Unified no es de ninguna de estas empresas ni tiene relación con ellas. Usa sus programas tal como los publican, y cada persona entra en ellos con su propia cuenta. Si quieres distribuir algo hecho con este código, mira antes qué pide cada una. [Anthropic](https://code.claude.com/docs/en/legal-and-compliance), por ejemplo, pide aceptar sus condiciones comerciales a quien publica un producto que use Claude Code.

## Para seguir desarrollándolo

| Carpeta | Qué hay |
|---|---|
| `core/` | El motor: lanza a las IA, hace las copias, junta los cambios. No sabe nada de la ventana. |
| `app/` | La app de escritorio, con [Tauri](https://tauri.app). Une el motor con la interfaz. |
| `ui/` | La interfaz: HTML, CSS y JavaScript que el navegador lee tal cual, sin paso de compilación. |

Para compilarla necesitas [Rust](https://rustup.rs) 1.91 o posterior y lo que pide tu sistema para las apps de escritorio ([lista completa](https://v2.tauri.app/start/prerequisites/)):

- **Windows:** Microsoft C++ Build Tools, con la opción «Desktop development with C++».
- **Mac:** `xcode-select --install`
- **Debian y Ubuntu:** `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`

```bash
cargo run --release
```

Las pruebas del motor usan git de verdad e IA de mentira (`core/tests/ia-de-prueba.sh`), así que no gastan uso:

```bash
cargo test --workspace
```

Para añadir otra IA cuyo programa hable ACP, empieza por `Agent` en `core/src/agent.rs`: el compilador te lleva por casi todo lo demás. En la ventana, su nombre, cómo se instala y su color están en `ui/text.js` y `ui/app.css`.

### Publicar una versión

Cambia `version` en `Cargo.toml`, cuenta qué trae en `NOVEDADES.md`, súbelo y pulsa «Run workflow» en [Actions → Instaladores](https://github.com/arnauuuuuu/unified/actions/workflows/instaladores.yml). GitHub hace los instaladores de Windows, Mac y Linux, los firma y, si salen todos, los publica en [Releases](https://github.com/arnauuuuuu/unified/releases). A quien ya tenga Unified le sale el aviso la próxima vez que la abra. En un repositorio público, GitHub [no cobra](https://docs.github.com/en/billing/concepts/product-billing/github-actions) por esto.

Para firmar hace falta una clave, que se crea una sola vez. En Windows, abre PowerShell, pega esto y sigue lo que te dice:

```powershell
irm https://raw.githubusercontent.com/arnauuuuuu/unified/main/.github/clave.ps1 | iex
```

La clave privada queda en tus Documentos y en un secreto del repositorio; la pública va en `app/tauri.conf.json`. No la pierdas: quien ya tenga Unified solo acepta versiones firmadas con ella, y con otra tendría que volver a instalarla a mano.

### Hacer los instaladores en tu ordenador

Con [Node.js](https://nodejs.org) a mano, cada sistema hace el suyo; el de Linux vale en sistemas iguales o más nuevos que el tuyo:

```bash
cd app
npx @tauri-apps/cli@2 build
```

El de Windows sale también desde Linux, con `sudo apt install nsis mingw-w64` y `rustup target add x86_64-pc-windows-gnu`:

```bash
cd app
npx @tauri-apps/cli@2 build --target x86_64-pc-windows-gnu --bundles nsis
```

`ui/vendor/preact.js` es [Preact](https://preactjs.com) con [htm](https://github.com/developit/htm) en un solo archivo. Para rehacerlo:

```bash
npm install preact@11.3.0 htm@3.1.1 esbuild
cat > entrada.js <<'EOF'
import { h } from "preact";
import htm from "htm";
export { render, createContext } from "preact";
export { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
export const html = htm.bind(h);
EOF
npx esbuild entrada.js --bundle --format=esm --minify --legal-comments=none --target=es2021 --outfile=preact.js
```
