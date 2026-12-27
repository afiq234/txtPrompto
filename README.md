# txtPromto

A desktop reader with an assistant beside the page. Select what you don't
understand and ask. Runs on Linux and Windows.

Opens PDF, EPUB, Markdown, text, HTML, and photos of pages.

![txtPromto](docs/images/home.png)

## Install

**Linux:** `scripts/install-linux.sh` builds it and adds it to your apps list and
desktop. `scripts/install-linux.sh --uninstall` removes it.

**Windows:** unzip `dist/txtPromto-windows.zip` and run `txtPromto.exe`, keeping
`pdfium.dll` beside it. For shortcuts, run
`powershell -ExecutionPolicy Bypass -File install.ps1`. The program is not
signed, so SmartScreen may warn. `scripts/build-windows.sh` makes the zip on Linux.

## Connect a model

Pick one from the menu under the question box. It says what is missing.

| Choice | How it connects | Set up |
|---|---|---|
| Claude | Claude Code on this computer | `claude auth login` |
| GPT (Codex) | Codex on this computer | `npm i -g @openai/codex`, then `codex login` |
| Grok | Grok CLI on this computer | `npm i -g @xai-official/grok`, then `grok login` |
| Ollama, LM Studio | A server on this computer | Start it and download a model |
| Claude, OpenAI, xAI API | The provider's web API | A key, or `ant auth login` for Claude |

Keys come from the environment, or from `~/.config/txtpromto/keys.env` with lines
like `OPENAI_API_KEY=...`. Make that file readable only by you.

Except with Ollama and LM Studio, the page text or image you ask about goes to
that provider.

## Sessions

Each book keeps its conversations with the assistant. Starting a new one puts the
last one away. The clock button at the top of the assistant lists them: choose one to
carry on, or delete it. Lock a session to keep it as it is; asking something while it
is open starts a new one.

## Roadmaps

The wand at the right end of the toolbar (Ctrl+M) opens a roadmap beside the
book: what to learn first, and where it leads. Drag the edge between them to share the
room, or drag a tab to the other side to swap them. Dropped on the other tab bar, or
in a narrow window, they become two tabs over one place.

Choose what to draw from the menu at the top left of the tab:

- **Whole book** reads all of it. A book too long for one question is read in parts
  first, and each part is one request to the model.
- **A chapter** from the table of contents draws only that.
- **Ask for something** draws what you describe, from the pages that say most about it.

Drag to move, Ctrl+wheel to zoom, and click a topic to go to its page. The model you
chose writes only the outline, as Mermaid text. The layout and the drawing are done on
this computer, with no drawing service. With Ollama or LM Studio nothing leaves the
computer at all. Finished maps are kept for each book.

## Edit a PDF

Select text on the page and choose **Edit Text** (F2), or open the editing tools with
the pen in the toolbar (Ctrl+Shift+E). All of it is in the PDF menu too.

- **Change text:** new words, font, size, bold, italic and colour, for just the words
  you selected. The rest of the paragraph wraps around them. Fonts installed on this
  computer can be used if their makers allow storing them in documents.
- **Add text** anywhere (Ctrl+Shift+T), or delete it (Delete).
- **Mark:** highlight, underline, strike out and comment, in five colours. Other PDF
  readers show these too.
- **Turn pages**, and undo or redo any change (Ctrl+Z, Ctrl+Shift+Z).

**The file you opened is never changed.** The first edit makes a copy beside it,
"Name (edited).pdf", and every later one is saved there. Ctrl+Shift+S saves the copy
somewhere else.

## Settings

Open them from the home screen, from File › Settings, or with Ctrl+, while reading.

- **Appearance:** light, dark, the same as the desktop, or by the light in the
  room; the themes used for each; accent colour; font, size and text colour.
- **Reading:** font, size, spacing and colour of the book's text. **Background
  colour** changes only what lies behind the book. **Keep the book's own
  colours** shows pages as they were made, whatever the theme.
- **General:** the loading animation (book and butterflies, a spinner, or none),
  opening the last book, and the language to translate into.

The font is Arial unless you choose another. Arial may not be shipped with other
programs, so where it is not installed the nearest font to it is used, such as
Liberation Sans, and the settings say so.

Every command is also in the menus and in the command palette (Ctrl+Shift+P).

## Change how it behaves

Tables hold what the settings don't. Copy a table from `assets/tables/` to `~/.config/txtpromto/`
(`%APPDATA%\txtpromto` on Windows), and keep only the rows you change. Rows are
matched by `id`.

| Table | Holds |
|---|---|
| `providers.toml` | Models and how to reach them |
| `assists.toml` | Explain, Simplify and the other buttons, with their prompts |
| `themes.toml` | Colours of the app and the page |
| `light.toml` | Which look suits which light or hour |
| `keys.toml` | Shortcuts |
| `menus.toml` | The menu bar |

In the code, `State` is plain data, `update(state, action)` changes it and returns
effects, and `Runtime` carries those out. Views only read state and dispatch actions.
The interface uses GPUI, and its reusable components are in `crates/kit`. See
[docs/ui-architecture.md](docs/ui-architecture.md).

## Safety

Text in a book is untrusted: it can contain instructions meant for the model.

- Command, file and web tools are switched off for the Claude, Codex and Grok CLIs.
- If Codex or Grok still tries to use another tool, the answer is stopped.
- Links and scripts inside documents are not run or fetched.
- Oversized archives and very deeply nested pages are refused or simplified.

## Known limits

- Light follows a sensor if the computer has one, and the clock otherwise.
- Stopping a web API or local model before its first word hides the answer, but
  the request may run on until the server replies.
- Text in scans, in drawings, and in scripts whose letters join or reorder, such as Arabic
  and Hindi, cannot be edited. Where a change would spoil the rest of a page, it is refused.
- A longer paragraph grows into free space below it, but does not push the next one down.
- Encrypted books (DRM) don't open.

## Develop

`cargo test --workspace` runs everything, including the interface without a window.
On a computer with little memory add `-j2`. `cargo run -p promto-kit --example gallery`
shows the components. Set
`TXTPROMTO_SHOTS=folder` to save pictures of each step. To try one model from a
terminal: `cargo run --release --example ask -- claude`.
