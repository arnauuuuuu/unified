# Unified

Claude y GPT trabajando a la vez en el mismo proyecto, desde una sola ventana y en tu ordenador. Cada una en lo que se le da mejor.

![Claude y GPT trabajando a la vez en una tienda de ejemplo](docs/trabajando.png)

## Qué puedes hacer

- **Repartir un encargo.** Escribes lo que quieres. Una de las dos mira el proyecto y propone quién hace qué, según los puntos fuertes de cada una. Lo retocas si hace falta y empiezan las dos a la vez.
- **Pedir lo mismo a las dos** y quedarte con la versión que más te guste.
- **Hablar solo con una**, dentro del mismo encargo.
- **Que una revise a la otra** y le pase lo que encuentre para que lo corrija.
- **Pasarle el trabajo a la otra** cuando a una se le acaba el uso.

Tu proyecto no cambia hasta que tú lo dices. Cada IA trabaja en su propia copia: ves sus cambios archivo por archivo, los pasas a tu proyecto con un botón y los puedes deshacer. Unified no hace commits ni cambia de rama.

![El reparto propuesto, a la espera de tu visto bueno](docs/plan.png)

## Ponerlo en marcha

Necesitas:

- [Rust](https://rustup.rs) 1.89 o posterior y [git](https://git-scm.com) 2.38 o posterior.
- [Claude Code](https://code.claude.com/docs/en/setup) y [Codex](https://learn.chatgpt.com/docs/codex/cli), con la sesión iniciada. Si falta algo, la propia ventana te dice qué instalar y cómo entrar.
- Lo que pide tu sistema para compilar apps de escritorio ([lista completa](https://v2.tauri.app/start/prerequisites/)):
  - **Mac:** `xcode-select --install`
  - **Windows:** Microsoft C++ Build Tools, con la opción «Desktop development with C++».
  - **Debian y Ubuntu:** `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`

Y después:

```bash
git clone https://github.com/arnauuuuuu/unified.git
cd unified
cargo run --release
```

La primera vez tarda unos minutos en compilar. Con `cargo install --path app` lo tienes como un comando más: `unified`.

## Cómo funciona

**Los programas oficiales.** Unified maneja `claude` y `codex` tal como los instalas, con tu sesión y tu configuración (`CLAUDE.md`, `AGENTS.md`, servidores MCP…). No ve ni guarda credenciales.

**Las copias.** Cuando empieza un encargo, cada IA recibe una copia de tu proyecto tal como está, con lo que aún no tenga commit. Las copias salen de un repositorio git aparte, así que tu `.git` solo se lee, y también funciona en carpetas sin git. Cuando pasas los cambios a tu proyecto se fusionan con lo que hayas tocado tú mientras tanto. Si algo choca no se toca nada, y puedes pedirle a la IA que lo resuelva.

**Los permisos.** Para trabajar usan su modo automático: editan su copia y ejecutan comandos sin preguntarte, y su propio programa frena lo que ve arriesgado ([Claude](https://code.claude.com/docs/en/permission-modes), [Codex](https://learn.chatgpt.com/docs/agent-approvals-security)). Eso reduce el riesgo, no lo elimina: los comandos se ejecutan en tu ordenador. Para repartir y para revisar solo pueden leer.

**El uso.** Gastan del límite de tus planes, igual que en la terminal ([Claude](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan), [Codex](https://learn.chatgpt.com/docs/auth.md)). Si una va con clave de API, que se paga aparte, la ventana lo avisa.

## Ajustes

Desde la ventana puedes cambiar qué se le da mejor a cada una (es lo que se lee para repartir), el modelo, quién propone el reparto y si quieres verlo antes de empezar.

Lo que git ignora no se copia, salvo lo que digas ahí. De serie se copian `.env`, `.env.local` y `.claude/settings.local.json`, y se comparten `node_modules` y `.venv` en vez de duplicarse.

Todo se guarda en `~/.unified`: los ajustes, los encargos y las copias. Con la variable `UNIFIED_HOME` puedes usar otra carpeta.

## Estado

Es la primera versión. Está probada en Linux, con Claude Code 2.1.355 y Codex 0.179.0 y respuestas simuladas: falta rodaje con cuentas de verdad. En Windows y Mac el código pasa la comprobación del compilador, pero todavía no se ha ejecutado.

Lo que conviene saber:

- Lo que una IA cambie en archivos que git ignora, como `.env`, se queda en su copia. Se le pide que te diga qué tienes que poner tú.
- En Windows, compartir `node_modules` con las copias necesita el modo de desarrollador del sistema. Sin él, las copias van sin esa carpeta.
- Si tu proyecto tiene submódulos de git, en las copias están vacíos.
- Si Unified se cierra de golpe en Windows o Mac, la IA que estuviera trabajando puede seguir un rato en su copia. En Linux se para sola.
- Está pensado para que lo uses tú, con tus cuentas. Si algún día lo distribuyes, Anthropic no permite ofrecer el inicio de sesión de claude.ai en productos de terceros: habría que ir con claves de API ([condiciones](https://code.claude.com/docs/en/legal-and-compliance)).

## Para seguir desarrollándolo

| Carpeta | Qué hay |
|---|---|
| `core/` | El motor: lanza a las IA, hace las copias, junta los cambios. No sabe nada de la ventana. |
| `app/` | La app de escritorio, con [Tauri](https://tauri.app). Une el motor con la interfaz. |
| `ui/` | La interfaz: HTML, CSS y JavaScript que el navegador lee tal cual, sin paso de compilación. |

```bash
cargo test --workspace
```

Las pruebas del motor usan git de verdad y dos IA de mentira (`core/tests/ia-de-prueba.sh`), así que no gastan uso.

Para generar un instalador, con [Node.js](https://nodejs.org) a mano (probado con el `.deb` de Linux):

```bash
cd app
npx @tauri-apps/cli@2 build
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
