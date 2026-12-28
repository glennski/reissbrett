# Troubleshooting

[Documentation](../README.md) › Troubleshooting

## Installing and starting

| Problem | What to do |
|---|---|
| macOS or Windows warns that the app is from an unknown developer | The releases are unsigned for now ([install](getting-started.md#install)). Check that the file came from the [releases page](https://github.com/glennski/reissbrett/releases) before allowing it. |
| A Linux build doesn't start on an older system | The official Linux builds need glibc 2.35 or newer; build from source otherwise. |
| The browser version stays blank | It needs WebGPU or WebGL2 and WebAssembly SIMD. Adding `?webgl` to the address forces WebGL2. |

## Files

| Problem | What to do |
|---|---|
| A document didn't come back after a crash | Start the app again: recovery copies open as unsaved documents. They are made every ten seconds at most, so the last seconds of work can be missing. |
| Text looks different after opening a file | A font is missing: **Text ▸ Missing fonts…** downloads or replaces it. |
| An exported file has another name than the layer | Export names are lowercased and normalised ([names](files.md#file-names-of-exports-and-downloads)). |
| An import lost something | `.fig`, `.sketch`, `.xd` and `.jam` import is best effort; the import report and the [file format comparison](../file-format-parity.md) say what is left out. |

## Server account

| Problem | What to do |
|---|---|
| "The server couldn't be reached" | Check the address and that the server answers in a browser. A bare host name means `https`; only `localhost` and `127.0.0.1` mean `http`. |
| "The email or password is wrong" | Sign in on the server's web page to check the account. |
| Warning about an unencrypted connection | The address starts with `http://`: password and files travel in clear text. Put the server behind TLS ([server](../server.md#behind-a-reverse-proxy-tls)). |
| A file says "Not on this computer yet" | It was never opened here; open it once while online. |
| "Changes waiting to be sent" stays | Open that file while the server is reachable. |
| You are asked to connect again | The sign-in expired or was revoked. Local copies and unsent changes are kept. |

## Downloads, plugins, agents

| Problem | What to do |
|---|---|
| Icons or fonts are refused from a script or agent | Only you can allow downloads, in the app. For a headless run whoever starts it may pass `--allow-font-downloads`; there is no such flag for icon libraries. |
| A plugin can't reach its server | Allow the server in **Plugins ▸ Manage plugins…** (desktop, by hand). A headless run reaches no server. |
| A plugin asks for its token again | Tokens are kept in memory until Reißbrett quits. |
| A plugin fails with a limit error | It used up its instruction, memory or log budget; the run was rolled back ([limits](../plugins.md#what-a-plugin-cant-do)). |
| The control channel refuses a request | Send the launch's token with the first request ([control protocol](../control-protocol.md)). |
| An MCP tool says a path is rejected | The path is outside the read and write roots the server was started with. |
| `mcp --headless` doesn't start | It needs `--automation-read-root` and `--automation-write-root`. |

## Reporting a bug

Open an issue at <https://github.com/glennski/reissbrett/issues> with the version
(`reissbrett --version`), your system and the steps. Remove private content from files you attach.
Report security problems **privately** through the repository's security advisories, not as an issue.
