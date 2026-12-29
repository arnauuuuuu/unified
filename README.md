<h1 align="center">
  <img src="docs/unified.svg" width="100%" alt="Unified">
</h1>

<p align="center">
  <strong>Run coding agents in parallel. Review their changes in one desktop app.</strong><br>
  Claude · GPT · Gemini · Grok · Kimi · Mistral · Local models
</p>

<p align="center">
  <a href="https://github.com/arnauuuuuu/unified/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/arnauuuuuu/unified?style=flat-square&amp;color=315eea&amp;label=release"></a>
  <a href="https://github.com/arnauuuuuu/unified/actions/workflows/instaladores.yml"><img alt="Installer workflow" src="https://img.shields.io/github/actions/workflow/status/arnauuuuuu/unified/instaladores.yml?branch=main&amp;style=flat-square&amp;label=installers"></a>
  <a href="#download"><img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/desktop-Windows%20%7C%20macOS%20%7C%20Linux-087f73?style=flat-square"></a>
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> ·
  <a href="#quickstart">Quickstart</a> ·
  <a href="#supported-agents">Agents</a> ·
  <a href="#how-changes-reach-your-project">How it works</a> ·
  <a href="#development">Development</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/panel-dark.png">
  <img src="docs/panel.png" width="100%" alt="Unified's dashboard showing six coding agents working on a shopping cart, with a shared project map and an activity timeline for each agent">
</picture>

<p align="center"><sub>Six agents working on a sample project. The app is available in English and Spanish. These screenshots show it in Spanish.</sub></p>

Give Claude the checkout screen and GPT the tax calculations. Ask a third agent to review the result, or give two agents the same bug and compare their fixes.

Unified uses the six **official CLIs** with your existing accounts and supports [local models](#local-agents) running on your computer. Each agent gets a **separate working copy** of your project, including uncommitted changes. Inspect the diffs, apply the work you want, and keep editing on your current branch.

<a id="instalarla"></a>

## Download

| Platform | Requirements | Latest installer |
| --- | --- | --- |
| Windows | Windows 10 or 11, x64 | [Download .exe](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-windows.exe) |
| macOS | macOS 13+, Apple silicon or Intel | [Download .dmg](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-mac.dmg) |
| Ubuntu / Debian | Ubuntu 24.04+ or Debian 12+, x86-64 | [Download .deb](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-linux.deb) |
| Fedora | x86-64 | [Download .rpm](https://github.com/arnauuuuuu/unified/releases/latest/download/Unified-linux.rpm) |

You’ll also need [Git 2.38+](https://git-scm.com/downloads) and at least one [supported CLI](#supported-agents). Unified checks for missing tools and walks you through setup.

<details>
<summary><strong>Windows</strong> · SmartScreen, WSL and Codex setup</summary>

The installer runs without administrator privileges. It does not have a Windows code-signing certificate. If SmartScreen warns you, verify that you downloaded the installer from this repository’s [Releases](https://github.com/arnauuuuuu/unified/releases) page before choosing **More info → Run anyway**. [Smart App Control](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003) can block the installer entirely.

Install Git and the agent CLIs directly on Windows. Unified cannot detect tools installed only inside WSL. For GPT, run `codex` once in a Windows terminal and configure its [Windows sandbox](https://learn.chatgpt.com/docs/windows/windows-sandbox). The fallback sandbox has weaker network restrictions.

</details>

<details>
<summary><strong>macOS</strong> · First launch and Git setup</summary>

Drag Unified into **Applications** and open it. The app is distributed without Apple notarization. If macOS blocks it, verify the download source, dismiss the warning, and go to **System Settings → Privacy & Security → Open Anyway**. macOS may ask for folder access again after an update.

If you need Git, run `xcode-select --install` in Terminal.

</details>

<details>
<summary><strong>Linux</strong> · Package commands and Ubuntu permissions</summary>

Open a terminal in the folder where you saved the package. The package manager installs Git as a dependency.

**Ubuntu or Debian**

```bash
sudo apt install ./Unified-linux.deb
```

**Fedora**

```bash
sudo dnf install ./Unified-linux.rpm
```

On Ubuntu 24.04, Codex may need a one-time [sandbox permission](https://learn.chatgpt.com/docs/sandboxing). If it does, Unified shows the command to run.

</details>

**Updates.** Unified checks GitHub at startup and every six hours while open. Choose **Update** to install a signed update and restart. You can also check from **Settings**. [Release notes](https://github.com/arnauuuuuu/unified/releases) are in Spanish.

## Quickstart

1. **Connect your tools.** Sign in to the CLIs you want to use. Open **Settings** and enable them under **Your agents**. Claude and GPT are selected by default. You can also use local agents alone.
2. **Open a project.** Choose **Open a project** and select a folder. Use the folder icon to switch projects or reopen a task. A Git repository is optional. Start with a project you trust and check the [file access defaults](#permissions-and-privacy).
3. **Describe the task.** Select two agents, choose **Split**, and press **Send**. The first time you send a task, choose which ignored files and folders to include in new copies. Try this in a storefront project.

   > Add a shopping cart with an itemized tax breakdown. Round tax per line item. Cover an empty cart and a discounted item with tests.

4. **Review the plan.** Edit the proposed tasks, move them between agents or assign stages, then choose **Start**. If one agent can handle the task, Unified explains why and lets you decide.
5. **Review the result.** Open an agent and click the changed file count to inspect its diff. Use **Preview** to [preview and test a combined change](#preview-and-test-changes). Use **Ask for a review by** to request a second opinion or **Apply to my project** to apply that agent’s changes. Choose **Undo** to take applied changes back out if they still revert cleanly. The work returns to the agent’s copy, so you can apply it again later.

<details>
<summary>See an example task split before the agents start</summary>

![Claude takes the cart page while GPT takes tax rounding and tests. The plan can be edited before approval.](docs/plan.png)

</details>

### Other ways to work

| Goal | In Unified |
| --- | --- |
| Compare two solutions | Choose **Both** with two configured agents or **Same task** with a larger team. Each selected agent gets the same request. Use **Compare** to view their diffs side by side. |
| Follow up with one agent | Select only that agent in the message controls. The conversation stays in the same task. |
| Get a second opinion | Ask another agent to review a diff. Use **See what changed** to check for edits since the review before requesting a fix. |
| Find an earlier task | Open **Projects and tasks**. Rename a task with the pencil. Search by name when a project has more than five. |
| Reopen a project you moved | Select it in the project list and choose its new folder. Its tasks come along. |
| Recover from a usage limit | Hand off the request alone or include the unfinished changes. Unified keeps the first agent’s copy intact. |

## Preview and test changes

1. **Set the order.** In an editable plan, agents in the same stage work in parallel. Each agent’s tasks stay together. The next stage receives the combined changes. Reserve an agent for **Final review** to review the result in a temporary read-only session. If a turn fails, retry it or cancel the remaining stages.
2. **Preview the merge.** Choose **Preview** or **Compare** in the dashboard or Chats. Select the proposals to combine. Use **By agent** to compare files side by side. If the changes conflict, adjust your selection. **Combinations** keeps a summary while the dialog is open.
3. **Run checks.** Under **Tests**, enter a program and its arguments, such as `cargo test`. Run it against the current project and the proposed result separately. Each run requires confirmation, can be stopped, and times out after two minutes.
4. **Apply the result.** **Apply to my project** checks that the preview is still current. If files changed, repeat the preview. Use **Undo** in the first selected agent’s conversation to undo the whole delivery. Unselected proposals stay available.

Tests run with your user permissions in temporary copies without Git history or ignored extras. To run them with folders you already share, such as `node_modules`, select **Use your project’s dependencies**. The tests can then modify those folders. Use direct arguments without pipes or redirects. Review the command and project code before confirming, since the program can access other files and the network.

## Follow the work

| View | What you can see |
| --- | --- |
| **Dashboard** | A project map, a timeline, and counts of active agents, reads, edits, and commands. Select an agent to open its conversation. |
| **Flow** | A larger map. Animated connections show which agents are working. Select **Back** to return from a conversation. |
| **Timeline** | Scrub through recorded events or press play. Each segment shows the last recorded event. Nearby events may be grouped. Replay never reruns a command. |
| **Chats** | Side-by-side conversations with model controls, tool output, and changes for each agent. |

Choose your preferred view, theme, language, and animation settings under **Settings → Appearance**. Unified remembers them. It can also send a desktop notification when a task finishes or needs you while you’re in another window. A pending plan opens in editable columns so you can reassign work before it starts.

<details>
<summary>See parallel conversations</summary>

![Two agents working on the same storefront request in separate conversations](docs/trabajando.png)

![Four agents with separate task assignments, tool activity and review controls](docs/varias.png)

</details>

## Supported agents

Install only the tools you plan to use. Each CLI uses its own sign-in and configuration, including project instructions such as `CLAUDE.md` and `AGENTS.md` and any configured MCP servers.

| Agent | Official CLI | Account and access |
| --- | --- | --- |
| Claude | [Claude Code](https://code.claude.com/docs/en/setup) | [Eligible paid Claude plan](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan) |
| GPT | [Codex](https://learn.chatgpt.com/docs/codex/cli) | [ChatGPT account](https://learn.chatgpt.com/docs/auth.md) |
| Gemini | [Antigravity CLI](https://antigravity.google/docs/cli) | [Google account](https://antigravity.google/docs/plans) |
| Grok | [Grok Build](https://docs.x.ai/build/overview) | [Grok account](https://docs.x.ai/x-subscription/usage-limits) |
| Kimi | [Kimi Code](https://www.kimi.com/code/docs/en/) | [Kimi Plus or higher](https://www.kimi.com/code/docs/en/kimi-code/membership.html) |
| Mistral | [Mistral Vibe](https://docs.mistral.ai/vibe/code/cli) | [Mistral account](https://mistral.ai/pricing), including the free tier with lower limits |

**Models and usage.** Each CLI agent starts with its default model. Change the model or reasoning level in Unified to affect the next message while keeping your terminal settings intact. Each agent reads the project independently and counts toward your provider’s usage limits. Unified warns you when it detects separately billed API key usage.

**Planning.** In **Settings**, describe each agent’s strengths, choose who proposes the plan, and decide whether to approve it before work begins. Two agents are a good starting point when the tasks touch different files.

<details>
<summary>Use Ollama or LM Studio to decide whether to split a task</summary>

A local model can recommend whether to use one agent or several. It receives the request, file names, and team descriptions. File contents stay out of this check. Your chosen coding agents still perform the work.

Start [Ollama](https://ollama.com) or [LM Studio](https://lmstudio.ai) with a downloaded model. For example, with Ollama you can run the following command.

```bash
ollama pull qwen3:14b
```

Select the model under **Settings → Who decides whether to split**. For a server on another computer, choose **It is on another computer** and enter its address. See [Ollama’s network settings](https://docs.ollama.com/faq) before exposing the service.

If the model takes more than two minutes, the configured planner makes the decision. On CPU-only machines, a 12B–14B model can approach that limit.

</details>

## Local agents

Start Ollama on port 11434 or LM Studio on port 1234. In **Settings → Your agents**, enable **Local 1** or **Local 2**, select a model, and save. Use **+ Add local agent** to add more. For llama.cpp or another compatible server, enter a loopback address such as `http://127.0.0.1:8080`. The server must support `/v1/models` and `/v1/chat/completions` without a key. On port 11434 Unified first tries Ollama’s native chat API and requests a ten-minute keep-alive. The server manages memory.

Choose a model that follows JSON instructions. Each agent can search paths, read text files, create files and replace files it has read. A turn allows eight rounds and 48,000 bytes of file content. Unified includes up to six shortened recent messages. Check the diff before applying changes, especially with small models.

**Command approval.** Review the executable, arguments and working directory before choosing **Run once**. Commands run with your user permissions and may access the network and files outside the copy. They time out after two minutes. The model receives the last 4,096 bytes of each output stream. Choose **Deny** if unsure. Planning and review disable commands and edits. A local endpoint may still forward data to a cloud provider.

## How changes reach your project

1. **Snapshot.** Unified records your current files, including uncommitted edits, in a separate local Git repository. The original repository’s branch, index, and commit history stay intact.
2. **Parallel work.** Each agent works in its own copy of that snapshot. You can keep editing the original files while the agents run.
3. **Review and apply.** Unified performs a three-way merge using the original snapshot, the agent’s work, and your current files. If the merge conflicts, that application leaves your files untouched. You can ask the agent to resolve the conflict and review the result again.

The [workspace implementation](core/src/mirror.rs) also handles folders without Git. Repositories nested inside your project are copied like any other folder. Git submodules appear as empty directories in agent copies. Shared folders such as `node_modules` are also linked inside each package of a monorepo.

## Permissions and privacy

> [!IMPORTANT]
> CLI agents can run commands on your computer without asking for approval each time. Separate working copies are not a security sandbox. Review the project, CLI permissions, and shared files before you start.

- **Secrets.** Unified initially suggests copying `.env`, `.env.local`, and `.claude/settings.local.json` if present. Choose **No extras** to skip ignored files and shared folders. Tracked files remain included. Open **Projects and tasks → Project copies** to change the selection for future copies. Existing copies keep their settings.
- **Shared dependencies.** Unified suggests linking `node_modules` and `.venv`. Installing or removing a package in a linked directory can affect your project immediately.
- **Network access.** Unified runs on your desktop and checks GitHub for updates. Each CLI communicates with its provider according to its own configuration. Provider requests can include code and prompts.
- **Storage.** Engine settings, task history, and working copies live in `~/.unified`. Set `UNIFIED_HOME` to use another directory. Display preferences and message drafts use the app’s local storage.

<details>
<summary>Compare permissions across agents</summary>

Planning and review use read-only access. During implementation, the CLI and its permission mode determine what an agent can do. Agents may also read files outside their copies.

| Agent | Writes outside the working copy | Command execution |
| --- | --- | --- |
| Claude | [Claude’s automatic review](https://code.claude.com/docs/en/permission-modes) decides | Automatic review |
| GPT | Blocked unless [Codex review](https://learn.chatgpt.com/docs/agent-approvals-security) approves | Sandboxed |
| Gemini | Automatic mode evaluates writes. Otherwise Unified blocks them. | [Sandboxed](https://antigravity.google/docs/sandbox) in [automatic mode](https://antigravity.google/docs/permissions). Otherwise limited to read-only commands. |
| Grok | Unified blocks direct writes | Grok reviews commands |
| Kimi | Unified blocks direct writes | Kimi blocks commands it flags as dangerous. There is no separate review. |
| Mistral | [Mistral’s automatic review](https://docs.mistral.ai/vibe/code/safety-approvals-permissions) decides | Automatic review |
| Local models | Direct edits stay in the copy. Approved commands can write elsewhere. | Unified asks before each command. |

Gemini’s automatic mode on Windows requires an up-to-date Windows 11 installation.

</details>

## Development

Unified uses **Rust**, **Tauri 2**, and **Preact**. The desktop app loads HTML, CSS, and JavaScript directly. There’s no frontend build step.

Install [Rust 1.91+](https://rustup.rs), Git 2.38+, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform.

```bash
git clone https://github.com/arnauuuuuu/unified.git
cd unified
cargo run --release
```

| Directory | Responsibility |
| --- | --- |
| [`core/`](core/) | Agent processes, task planning, project copies, diffs, and merges |
| [`app/`](app/) | Desktop window, native commands, and updater |
| [`ui/`](ui/) | Dashboard, timeline, conversations, and settings |
| [`tests/`](tests/) | Frontend activity, replay, and translation tests |

See the [development guide](docs/development.md) for platform setup, tests, agent integrations, and release builds.

### Feedback and contributions

[Report a bug](https://github.com/arnauuuuuu/unified/issues/new) with your OS, Unified version, CLI version, and the smallest steps that reproduce it. Please remove secrets and private code from logs and screenshots.

For a pull request, describe the user-facing change and how you tested it. Include a screenshot for visual changes.

---

Unified is an independent project. Each provider’s terms apply to its CLI and services. Review those terms before redistributing integrations, including [Anthropic’s commercial terms](https://code.claude.com/docs/en/legal-and-compliance).
