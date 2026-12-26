# Orjus Hub

[Русский](README.ru.md)

A Windows window with every AI session on this PC: Claude Code (desktop app and terminal, any number of accounts), Codex, OpenCode and free models. Open chats side by side, write into them, move a chat to another model and hand tasks between providers.

The interface is English by default. Russian is in **Menu → Settings → Language**.

## Features

- Finds sessions by itself at start. Nothing to import.
- Several chats on screen at once; panes can be dragged and resized.
- Send messages, start sessions, pick model and thinking level, attach files, stop.
- Limits where the provider reports them; your own thresholds that block sending.
- Context as "used of total" for each model, and tokens spent in the last 5 hours and 7 days counted from local logs.
- Model list with context window, longest answer and price where known.
- Task board and "lead chats" that hand tasks to other providers.
- Themes: dark, light, OLED and your own; rounded or sharp corners.
- Any number of Claude accounts: you sign in yourself in a terminal.

## Install

You need Windows 10 or 11, [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) (already in Windows 11), [Git](https://git-scm.com/download/win), [Rust](https://rustup.rs) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++".

```powershell
git clone https://github.com/godes2020/orjus-hub.git
```

```powershell
cd orjus-hub
```

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc
```

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

The program appears as `app\OrjusHub.exe`.

## Connecting providers

The app reads what these tools write to disk themselves. Install the ones you use, sign in to each and have at least one conversation.

| Provider | Install and sign in | Check |
|---|---|---|
| Claude, desktop app | [claude.ai/download](https://claude.ai/download), Code tab | sessions show up in the list |
| Claude Code, terminal | `irm https://claude.ai/install.ps1 \| iex`, then `claude auth login` | `claude auth status` |
| One more Claude account | **Settings → Claude accounts → Add Claude**, with a step-by-step guide there | "Check sign-in" button |
| Codex | `npm install -g @openai/codex`, then `codex login` (or the app) | `codex --version` |
| OpenCode | `npm install -g opencode-ai`, then `opencode auth login` | `opencode --version` |
| OpenRouter, NVIDIA | add the key in OpenCode: `opencode auth login` | sessions on their models are listed separately |

You enter keys in those tools. Orjus Hub never asks for them.

## Limits of the app

- Chats on claude.ai and chatgpt.com, and API requests by key, live on the providers' servers and cannot be loaded.
- Claude's remaining limit is visible only for an account signed in from the terminal. NVIDIA and OpenCode do not report it.
- Video and audio reach the model only as file paths.
- The "Free model gateway" section needs a local gateway (`~\.claude\freecc`) that is not part of this repository. Without it the section is just empty.
- Sending messages has had little testing. This is an early version.

## Security

- The app does not open `auth.json`, `.credentials.json`, `.env` or key files.
- Anything that looks like a key or token in a chat is replaced with `••••[hidden]`. This is pattern matching, not a guarantee.
- Chat text is shown without HTML and without loading images. Links open in your browser only on click.
- No network ports of its own and no telemetry.
- Messages are sent only when you send them (or when you turned on "run on its own" for a lead chat).

## Tests

```powershell
cargo +stable-x86_64-pc-windows-msvc test -j 4 --manifest-path src-tauri\Cargo.toml
```

## Icons

Logos: [`@lobehub/icons-static-svg`](https://www.npmjs.com/package/@lobehub/icons-static-svg), MIT (© LobeHub). Trademarks belong to their owners. This project is not affiliated with Anthropic, OpenAI or other providers.

Icons: [`lucide-static`](https://lucide.dev), ISC (© Lucide Contributors).
