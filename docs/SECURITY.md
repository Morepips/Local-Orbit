# Security notes

## Current boundary

The model connection is limited to an OpenAI-compatible HTTP endpoint on the same computer. The app does not accept a cloud API key or save a credential. Rust validates loopback hostnames/IPs, bypasses system proxies for these local requests, uses request timeouts, and refuses HTTP redirects. The frontend has no direct filesystem or shell plugin access; narrow Rust commands expose file and terminal operations under the selected composer access profile.

Appearance, local endpoint/model selection, and access preference are stored in the app's local browser storage. Regular chat history is also stored locally so it can be reopened; use Delete all history to remove it from Orbit. Incognito chats are never written to history and are discarded when the app closes. Ask is the default access mode. If a user explicitly confirms Full access, that preference restores automatically on future launches until switched back to Ask. Desktop tools follow the selected mode, so Ask still requires per-action approval and Full runs requested actions automatically.

Prompts and the current chat context are sent to the configured local model service when the user sends a message. Agent activity is kept in memory only. Appearance preferences (theme, font, sizing, bubble styling, and a resized background image), plus regular chat history, are stored in local app storage. File contents and terminal output are sent to the configured local model as tool results. Deleting history removes it from Orbit but does not claim a secure forensic erase of the storage device.

Orbit does not require an account and does not send chat history, settings, or activity logs to the project. Background research sends the model-generated query to DuckDuckGo over HTTPS by default. To use a self-hosted instance, set ORBIT_SEARXNG_URL to its local HTTP base URL (for example, http://127.0.0.1:8888) before starting Orbit and enable JSON in the SearXNG search formats. SearXNG may forward queries to the engines you configure. Orbit does not follow redirects or fall back to another provider. Raw tool queries and results are omitted from saved chat history. The original user message and final answer can still be saved locally when history is enabled. Automatic update checks (which users can disable) contact the configured public GitHub release manifest and may reveal the normal network request metadata and installed app version to GitHub. Checks do not install anything; users choose when to install a release.

## Agent tools

- **Ask before actions** is the default. The model can request a tool, but Orbit shows its input and waits for per-action approval before invoking Rust.
- **Full access** requires an explicit confirmation and can be remembered across launches until switched back to Ask. It automatically runs model-requested file, terminal, and desktop tools with the current user's permissions. Use only with a trusted model; untrusted files or prompts can steer it toward harmful actions.
- File listing and reading accept absolute paths or paths relative to the user's home directory. Reads are limited to 512 KB (tool output is truncated at 48 KB). Writes are limited to 512 KB, reject symbolic-link targets, and require an existing parent directory.
- Terminal commands start in the user's home folder unless another working directory is specified. They execute as the current user and can access files elsewhere, launch programs, or use the network. A command has a three-minute limit; the selected access profile does not create an OS sandbox. The persistent PowerShell tool keeps its working directory and variables between calls, so earlier commands affect later ones. A timeout or an explicit reset discards that session.
- Agent tools use OpenAI-compatible tool calling. If a model rejects tool calling, Orbit falls back to plain chat for that turn.
- Desktop tools follow the saved Ask or Full access mode. Ask requires approval per tool action; Full runs requested actions automatically. There is no separate desktop permission prompt. Agent activity shows the active state and a Stop control.
- Screen captures and Windows OCR results are sent to the configured local model endpoint. Raw images and OCR are omitted from saved history. Assistant replies may include text read from the screen.
- Named controls use Windows UI Automation where supported. On other platforms, the model can use a fresh screenshot with mouse coordinates, typing, and supported key presses. Screen images are sent to the configured local model endpoint, so visual reading depends on that model supporting image input. Drag gestures are not available. Ask mode requests approval for each computer-use tool call. Full access runs requested computer-use actions automatically; there is no second desktop permission prompt.
- The chat Stop button and Shift + Esc cancel the current turn and dismiss its overlay. An action already sent to Windows can finish. Pausing desktop control also blocks subsequent desktop tools and clears screenshot previews and screen context.
- Mouse coordinates are based on a screenshot preview of the selected display. Each move/click requires the latest capture ID; coordinate captures are consumed on use, expire after 30 seconds, and are rejected if the captured display geometry has changed. Preview pixel centers map to validated physical display dimensions, including non-primary display origins and scaling. Windows cursor placement uses native desktop coordinates and DPI awareness.

## Important limits

“Localhost” is a boundary, not a guarantee that the model service is trustworthy. Any software listening on the configured loopback port can receive prompts. Do not expose an unauthenticated local model router to your network. The model can return inaccurate or malicious text; Orbit renders it as plain text and does not execute it.

This early build compiles, but has not received an independent security review. Do not use it for sensitive workflows yet.

## Computer-use review notes

- Manually verify screen capture and mouse coordinate mapping across multiple monitors, different scaling factors, rotated displays, and display reconfiguration.
- Add security-focused tests for screen permissions, coordinate mapping, screenshot lifetime, Stop behavior, and approval enforcement.
- The app does not provide OS-level isolation. An enabled mouse action can affect any visible application, and a local model endpoint may be exposed by other software on the computer.
- Add cloud providers only after putting credentials in the operating system credential store and clearly disclosing where prompts go.



### Discovery and task boundaries

Recursive file search skips common credential stores and private key filenames. This reduces accidental exposure during broad searches. Direct reads, shell commands and files with unexpected names can still expose sensitive data. Check the requested path and arguments in Ask mode. Use a trusted local model and review changes before sharing.

The ten-read limit and command classification control repeated work. They do not authorize commands or restrict operating system privileges. The relay tool can execute text from another window. Use it only with trusted content and review commands before execution.
