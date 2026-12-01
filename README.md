# Local Orbit

Local Orbit is an open-source, local-first AI desktop workspace. It connects to a local OpenAI-compatible model service through a Rust desktop backend.

![Local Orbit](docs/screenshot.png)

## Current milestone

- Ten distinct appearance presets, including light and dark Liquid Glass styles. Theme, font, text size, bubble color, and glass controls persist on this device.
- Adjustable glass surface opacity and blur, message bubble shape/color, system font selection, and session-only background images.
- Connects to a local `/v1` endpoint and lists its available models.
- Connects to a user-configured local model endpoint, lists available models, and lets users select one for the session.
- Keeps connection, model selection, bounded generation settings, and optional thinking mode together in the **Local AI** settings tab. Unchanged values use the model server's defaults.
- Shows elapsed turn time and model tokens per second beneath each answer when the local server reports timing data. If it does not, the UI labels its end-to-end rate as an estimate.
- Lets you switch models from the header or provider settings; both selectors stay synchronized.
- Sends chat requests directly to the selected local model.
- Shows visible request state while the model is responding.
- Asks Windows to keep the computer awake only while a request is actively running; display timeout still works. A local model service may need to load an unloaded model when a request arrives.
- Starts new conversations with local history on; Incognito remains a one-click per-chat option. Saved history and appearance preferences stay in local app storage. API keys are not supported in this build; background images are saved with appearance preferences.
- Includes starter skills for desktop recovery, focused task completion, and careful file edits. Skills can be edited, disabled, or removed; personal memory remains opt-in.
- Agent runs continue until the model finishes or the user presses Stop; the composer shows elapsed time and a rough ETA that improves from completed runs.
- Starts in **Ask before actions**. You can explicitly confirm **Full access** and choose to keep that preference across launches until you switch back to Ask.
- Agent tools list/read/write user-accessible files and run commands in the current operating system's shell without a project picker. Desktop work uses Windows UI Automation for named controls when available, then a fresh screen capture and mouse coordinates when controls are not exposed. It can also type text and press keys. Ask mode requests approval for each operation; Full access executes model-requested operations automatically and runs terminal commands with the user's full account permissions.
- The Rust backend accepts only HTTP loopback endpoints (`localhost`, `127.0.0.1`, or another loopback IP). Redirects are disabled.
- Local requests bypass system proxy settings so a proxy cannot intercept the loopback connection.
- The frontend has no direct filesystem, shell, screen capture, or mouse permissions. Narrow Rust commands perform agent tools. Desktop access follows the composer mode: Ask requires approval for each tool action; Full access can act when the user's request needs it. Full access is off by default, and an explicitly confirmed preference can restore it on future launches until switched back to Ask. Coordinate moves/clicks require a fresh capture, validate the display layout, map preview pixels to native display pixels, and consume the capture token.
- Captures are sent to the configured loopback model endpoint, held in memory, and stripped from saved chat history. Stopping desktop control pauses it for the current run and clears displayed previews and image context. Mouse move, click, vertical scroll, typing, and key presses are supported; drag gestures are not. For each task, the model can choose between terminal commands, native controls, and visual mouse input.
- All model requests and visible status updates run through a small Rust command surface.

This is an early starter project, not a finished secure AI agent. Tool use requires a model/API with OpenAI-compatible tool calling. Full access is powerful: terminal commands run with the current Windows user's account and can access files outside any project; desktop actions affect the visible desktop. Use Ask before actions unless you trust the model and its inputs.

See [the security notes](docs/SECURITY.md) and [the roadmap](docs/ROADMAP.md) for the planned agent milestones.

## Run on Windows

The frontend is static HTML/CSS/JavaScript, so Node.js is not required. Install the Rust toolchain and Windows desktop prerequisites using the [official Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/). Then install the Tauri CLI and run the desktop app:

`cargo tauri dev` runs Local Orbit as a child of the development terminal. Closing that terminal stops the development app. For a terminal-free launch, build and install the Windows installer below, then open Local Orbit from its Start menu shortcut.

On Windows, use the **Local Orbit** shortcut for the stable release build. Use the **Local Orbit Dev** desktop shortcut to run `run-local-orbit.cmd`. It builds from this source tree with `tauri.dev.conf.json` into the ignored `src-tauri/target-user-build-v2` folder. The Dev build has a separate Windows app identity and local settings, so it can be tested alongside the stable app. It does not publish or push changes. Close Local Orbit Dev before rebuilding so Windows can replace its executable. The equivalent `run-local-orbit.ps1` is also included for developers whose PowerShell policy allows local scripts. Avoid opening copied executables from build or backup folders.

```powershell
cargo install tauri-cli --version "^2"
cd src-tauri
cargo tauri dev
```

Build a distributable installer with:

```powershell
cargo tauri build
```

## Connect a local model

Open **AI providers**, enter an HTTP endpoint bound to this computer, and choose **Connect and list models**. Local Orbit can use any model returned by an OpenAI-compatible local service that supports the features you need.

Only use an endpoint bound to your own computer. This starter does not accept API keys or remote endpoints. A future cloud-provider integration must use the operating system credential store and a clearly identified destination.

Appearance and local connection preferences are saved on this device. Regular chat history is stored locally and can be deleted per chat or wiped from Privacy settings. New chats use history by default; turn on Incognito from the composer to keep a chat out of history. Incognito chats are discarded when Local Orbit closes. Local Orbit starts on Home and does not automatically reopen the last conversation. Ask before actions is the default. If you explicitly confirm Full access, that preference is saved on this device and restored on launch until you switch back to Ask.

## Choose an access profile

1. The composer starts in **Ask before actions**. Ask Local Orbit to work; inspect each file or command request and choose **Allow once** or **Deny**.
2. To skip individual prompts, use the composer access menu and choose **Full access**. Confirm when enabling it. Local Orbit saves this explicit choice on the device and restores it across launches until you switch back to Ask before actions.

There is no folder picker. Relative paths start from your user home folder; absolute paths can access any location your account can access. Commands run from your home folder by default or from a working directory specified in the request. Agent mode requires a local model service that supports OpenAI-compatible tool calling.

## Security design

- Rust owns network requests; the UI cannot make arbitrary direct network requests under the configured Content Security Policy.
- Requests are limited to loopback hosts and HTTP, with short connection timeouts and redirects disabled.
- Tauri exposes no general shell or filesystem plugins. Agent tasks use narrow Rust commands; Ask mode requires per-action approval, while Full access requires a separate session confirmation.
- Model replies are inserted as text, never interpreted as HTML.
- The desktop agent shows each current action. Ask mode requests approval; Full access is an explicit, temporary choice.

## GitHub

Keep `main` as the stable version and do new work on a feature branch. For example, push your branch and open a pull request on GitHub:

```powershell
git switch -c feature/my-change
git add README.md frontend/app.js
git commit -m "Describe the change"
git push -u origin feature/my-change
```

Review the diff before committing with `git status` and `git diff`. The `.gitignore` excludes the local release and Dev build folders, so compiled executables do not get pushed with the source. Keep source assets, such as icons, in Git when the app needs them to build. Push a feature branch for review, then merge it to `main` when you want that change in the stable build.

After changes are reviewed and merged into `main`, update the app version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.lock`, then push a matching version tag such as `v0.1.2`. GitHub Actions audits the Windows dependencies, builds and signs the Windows app, and publishes the installers plus updater manifest. Installed apps check GitHub at startup and in Settings; users choose whether to install. Updater signing keys belong in GitHub Actions secrets; never add them to the repository. Dev builds do not publish updates on their own.



## Music apps

Local Orbit can ask the Spotify desktop app to play a song by controlling its window through Windows UI Automation. It does not download, copy or stream any music, and it does not use Spotify's servers or API. Spotify is a trademark of Spotify AB. This project is not affiliated with, endorsed by or sponsored by Spotify. Please follow Spotify's terms of service, and do not use Local Orbit to inflate play counts.

