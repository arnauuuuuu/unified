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

## Instalarla

Descarga el instalador de la [última versión](https://github.com/arnauuuuuu/unified/releases/latest):

- **Windows 10 y 11:** el `.exe`. No pide permisos de administrador. Como no está firmado, Windows avisa de que lo ha protegido: pulsa «Más información» y «Ejecutar de todas formas».
- **Mac** (macOS 13 o posterior, con chip de Apple o Intel): el `.dmg`. Arrastra Unified a Aplicaciones y ábrela. La primera vez macOS no te deja: cierra el aviso sin tirarla a la papelera, ve a Ajustes del Sistema → Privacidad y seguridad y pulsa «Abrir igualmente».

Unified trabaja con tres programas: [git](https://git-scm.com) 2.38 o posterior (en Mac, `xcode-select --install`), [Claude Code](https://code.claude.com/docs/en/setup) y [Codex](https://learn.chatgpt.com/docs/codex/cli), con la sesión iniciada en los dos últimos. Si falta algo, la propia ventana te dice qué instalar y cómo entrar.

En Windows, además:

- Los programas tienen que estar en Windows. Los que tengas dentro de WSL no los ve.
- Abre `codex` una vez en la terminal y acepta la [protección que te propone](https://learn.chatgpt.com/docs/windows/windows-sandbox). Mientras no elijas ninguna, Unified usa la que no necesita permisos de administrador, que corta peor el acceso a internet.
- Si Windows bloquea Unified sin dejarte seguir, es el [Control Inteligente de Aplicaciones](https://support.microsoft.com/es-es/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions), que no admite excepciones: solo deja pasar programas firmados o muy conocidos.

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

Es la primera versión. Está probada en Windows (Server 2025, con la misma base que Windows 11), en un Mac con chip de Apple (macOS 26) y en Linux, con Claude Code 2.1.355 y Codex 0.179.0 y respuestas simuladas. Sin probar todavía: cuentas de verdad, Windows 10 y Mac con Intel.

Lo que conviene saber:

- Lo que una IA cambie en archivos que git ignora, como `.env`, se queda en su copia. Se le pide que te diga qué tienes que poner tú.
- `node_modules` y `.venv` son los mismos en tu proyecto y en las copias: si una IA instala o quita paquetes, también cambian en el tuyo.
- Si tu proyecto tiene submódulos de git, en las copias están vacíos.
- Está pensado para que lo uses tú, con tus cuentas. Si algún día lo distribuyes, Anthropic no permite ofrecer el inicio de sesión de claude.ai en productos de terceros: habría que ir con claves de API ([condiciones](https://code.claude.com/docs/en/legal-and-compliance)).

## Para seguir desarrollándolo

| Carpeta | Qué hay |
|---|---|
| `core/` | El motor: lanza a las IA, hace las copias, junta los cambios. No sabe nada de la ventana. |
| `app/` | La app de escritorio, con [Tauri](https://tauri.app). Une el motor con la interfaz. |
| `ui/` | La interfaz: HTML, CSS y JavaScript que el navegador lee tal cual, sin paso de compilación. |

Para compilarla necesitas [Rust](https://rustup.rs) 1.89 o posterior y lo que pide tu sistema para las apps de escritorio ([lista completa](https://v2.tauri.app/start/prerequisites/)):

- **Windows:** Microsoft C++ Build Tools, con la opción «Desktop development with C++».
- **Mac:** `xcode-select --install`
- **Debian y Ubuntu:** `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`

```bash
cargo run --release
```

Las pruebas del motor usan git de verdad y dos IA de mentira (`core/tests/ia-de-prueba.sh`), así que no gastan uso:

```bash
cargo test --workspace
```

Para publicar una versión, cambia `version` en `Cargo.toml`, súbelo y pulsa «Run workflow» en [Actions → Instaladores](https://github.com/arnauuuuuu/unified/actions/workflows/instaladores.yml). GitHub hace los instaladores de Windows y Mac y los deja en [Releases](https://github.com/arnauuuuuu/unified/releases). Mientras el repositorio sea privado, cada vez gasta minutos de [GitHub Actions](https://docs.github.com/en/billing/reference/actions-runner-pricing): unos 10 de Windows y 3 de Mac, entre 0,30 y 0,40 dólares de los que incluye tu plan.

Para hacer el instalador en tu ordenador, con [Node.js](https://nodejs.org) a mano:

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
