# Orbit

**Stay in local orbit.**

A local-first desktop AI app for Windows, built with Rust and Tauri. It talks to a model running on your own machine, and it can optionally work as an agent that reads files, runs terminal commands, and uses the mouse and keyboard.

![Orbit](docs/screenshot.png)

## Status

Work in progress. I built this for my own use and made it public in case it is useful to someone else. Expect rough edges, missing features, and breaking changes. Issues and suggestions are welcome.

## Read this first

The agent can run commands with your Windows account's full permissions and control your mouse and keyboard. It starts in **Ask** mode, which asks before every action. **Full access** skips those prompts and stays off until you turn it on. Use it at your own risk. This is not a hardened security product, and it is provided as is, with no warranty (see [LICENSE](LICENSE)).

## What it does

- Chats with any model served by a local OpenAI-compatible endpoint. Localhost only, no API keys, no cloud.
- Type `/run Get-Date` to execute an exact PowerShell command using the current approval mode. Natural-language requests still use the model.
- Model switching, generation settings, optional thinking mode, and a speed readout per reply.
- Agent tools for files, the terminal, Windows UI Automation, and screen capture with Windows OCR and mouse and keyboard input. Needs a model that supports tool calling.
- Bundled [REA](https://github.com/morluto/rea) for static JavaScript and Electron application structure reports. Ask Orbit to inspect a local application folder with REA.
- Ask and Full access modes, with each action visible while it runs.
- A click-through desktop overlay with a pointer marker. Press **Shift + Esc** or click **Stop** to cancel the current turn.
- Editable skills with templates, local chat history, and an Incognito option per chat.
- Thirteen appearance presets, including Liquid Glass styles.
- Update check against GitHub releases. You choose whether to install.

## Install

Download the latest installer from [Releases](https://github.com/Morepips/Local-Orbit/releases). Windows may show a SmartScreen warning because the installer is not code-signed with a Windows certificate. Windows only for now.

You also need a local model server that exposes an OpenAI-compatible `/v1` endpoint. In **Settings â†’ Local AI**, choose an Ollama, LM Studio, or llama.cpp preset, or enter a custom local endpoint, then connect.

Orbit starts with the server's defaults. Use the reasoning menu next to the model picker for **Fast** replies or **Deep** effort on more involved tasks. **Settings â†’ Local AI** has reply length and creativity controls, plus advanced sampling options for compatible servers. Reasoning effort also applies when the agent calls a model between tool steps. GPU placement and speculative decoding are configured on the model server.

Windows may list an older Local Orbit installation separately from Orbit. Keep app data if you uninstall the older entry so Orbit retains your chats and settings.

## Build from source

Install the Rust toolchain and the [Tauri prerequisites for Windows](https://v2.tauri.app/start/prerequisites/). The frontend is plain HTML, CSS, and JavaScript. On Windows, the build uses PowerShell 7 to stage the pinned REA and Node.js runtime in the installer. The Windows x64 MSI includes CPython 3.14.11 and portable MinGit 2.56.1.2. Orbit adds bundled Python, Node and Git to its terminal sessions without changing the system PATH. Standard-library scripts need no separate interpreter installation. Project dependencies, pip, npm and a model endpoint are separate.

```powershell
cargo install tauri-cli --version "^2"
pwsh -NoProfile -File .github/scripts/stage-rea.ps1
cd src-tauri
cargo tauri dev
```

To build an installer, run `cargo tauri build`. The `run-local-orbit.cmd` script builds a separate Dev app that can run next to the stable one.

## Privacy and security

- For reading public HTTPS pages, Orbit can extract page text and link labels in a separate HTTP client. It uses an exact link supplied in the request or returned by public search, checks and pins the public address, and fetches only HTML. The reader does not send your browser cookies, execute page scripts, follow redirects, or use your signed-in tabs. Interactive browsing still uses the desktop tools and your selected access mode.
- Orbit saves settings locally on your PC, including the access mode you choose. Chat history and personal AI memory are separate opt-ins, both off by default. Incognito chats skip saved personal memory and chat history. Clearing a chat does not delete separately saved memories.
- Orbit sends model requests to the configured loopback endpoint. Background web research uses DuckDuckGo with the keyless [Mwmbl API](https://developer.mwmbl.org/) as a fallback when DuckDuckGo blocks a lookup. Both services enforce rate limits, and Orbit waits before trying a throttled provider again. Mwmbl says it does not retain search queries. See its [API privacy policy](https://developer.mwmbl.org/privacy/). Set `ORBIT_SEARXNG_URL` to use your local SearXNG service as the sole search provider. Orbit omits raw search tool queries and results from saved history. User messages and final answers follow the chat history setting.
- Full access runs tools without approval prompts. The agent is told to ask before deleting, sending, buying, or installing, but a model can ignore that instruction. Use Ask mode when it matters.
- Raw screen captures and screenshot OCR go only to your local endpoint, stay in memory, and are stripped from saved history. Assistant replies may include text read from the screen.
- Chat history stays on your device and can be deleted per chat or wiped in settings.
- The frontend has no direct filesystem, shell, or mouse access. It goes through a small set of Rust commands.

More detail is in [docs/SECURITY.md](docs/SECURITY.md). Plans are in [docs/ROADMAP.md](docs/ROADMAP.md).

## Contributing

`main` is the stable branch. Work on a feature branch and open a pull request.

To release, bump the version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.lock`, then push a matching tag such as `v0.1.3`. GitHub Actions publishes the verified signed updater and installers before moving older stable releases to drafts. The public download page shows the latest stable release. Windows publisher trust requires separate Authenticode signing of the app and installer. Keep signing keys out of the repository. [Microsoft's Windows code signing guidance](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options)

## Notes

Orbit can ask the Spotify desktop app to play a song by controlling its window. It does not download, copy, or stream music and does not use Spotify's servers or API. Spotify is a trademark of Spotify AB, and this project is not affiliated with it. Please follow Spotify's terms of service.

## License

MIT. See [LICENSE](LICENSE).

## Relay safety

Full access mode runs relay commands without asking. Ask mode (the default for new installs) prompts before anything beyond simple read-only commands. Press Esc at any time to stop the relay.



### Local tools on Windows

The Windows x64 installer includes the runtimes for built-in local search, file editing, Git inspection and standard-library Python and Node scripts. A running model server is required. Initial discovery checks loopback ports 1235, 11434, 1234, 8080 and 8000 concurrently. For other ports use **Connect a model**. Online search and weather need network access. Tools that control specific apps require those apps or their web services. Project-specific packages and compilers remain separate.

The portable Git distribution includes its license and comes from the [Git for Windows 2.56.1.windows.2 release](https://github.com/git-for-windows/git/releases/tag/v2.56.1.windows.2). To check tool routing after staging, run `src-tauri\resources\rea-runtime\node.exe --test tests/tool-routing.test.cjs` from the project root.
