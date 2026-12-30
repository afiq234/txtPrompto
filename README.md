<p align="center">
  <img src="assets/icon/icon-256.png" width="128" alt="txtPromto icon">
</p>

<h1 align="center">txtPromto</h1>

<p align="center">
  <b>Read anything. Ask about what you don't understand, right beside the page.</b>
</p>

<p align="center">
  <a href="#install"><b>Install</b></a> ·
  <a href="#connect-a-model">Connect a model</a> ·
  <a href="#make-it-yours">Make it yours</a> ·
  <a href="#contribute">Contribute</a>
</p>

txtPromto is a desktop reader for Linux and Windows with an AI assistant built in.
Open a book, a paper or a photo of a page. When a passage stops you, select it and
ask. The answer appears next to the text, so you never lose your place or copy
paragraphs into a chat window.

It is written in Rust and developed in the open. Everyone is welcome to use it,
report what breaks and help build it.

![The home screen of txtPromto](docs/images/home.png)

## Install

| Your computer | Get it |
|---|---|
| **Windows** 10 or 11 | **[Download the installer](https://github.com/afiq234/txtPrompto/releases/latest/download/txtPromto-Setup-x64.exe)** and open it |
| **Linux**, any distribution | Run the command below |
| **Ubuntu, Debian, Mint** | Or **[download the .deb package](https://github.com/afiq234/txtPrompto/releases/latest/download/txtPromto-linux-amd64.deb)** and open it |

For 64-bit Intel and AMD computers. Every version is on the
[releases page](https://github.com/afiq234/txtPrompto/releases).

### Windows

Open `txtPromto-Setup-x64.exe`. It installs for your user, with no questions and no
administrator password, adds shortcuts to the desktop and the Start menu, and opens
txtPromto.

The installer is not signed yet, so Windows may say "Windows protected your PC". Choose
**More info**, then **Run anyway**.

To remove it, go to **Settings › Apps › Installed apps**.

### Linux

```sh
curl -fsSL https://github.com/afiq234/txtPrompto/releases/latest/download/install.sh | sh
```

This installs for your user, without `sudo`, and adds txtPromto to your apps list and
desktop. It needs a system from 2022 or later, such as Ubuntu 22.04. To remove it:

```sh
curl -fsSL https://github.com/afiq234/txtPrompto/releases/latest/download/install.sh | sh -s -- --uninstall
```

If you prefer the package, download it and run:

```sh
sudo apt install ./txtPromto-linux-amd64.deb
```

### Updates

txtPromto looks for a new version when it starts and every four hours. It downloads it in
the background, checks it, and installs it when you close the app. To have it at once,
choose the round arrow at the top right, **Restart to Update**; your book opens again. The `.deb`
package updates only with that button, because it needs your password.

When a new version is ready, a popup in the bottom left corner says so for a minute, or
until you close it. The round arrow stays until you update. The popup comes back as
a reminder every four hours, and when you open the app again without having updated.

The first time a new version opens, it shows what changed since the one you had. To read
that again, choose **Help › What's New**.

You can switch updates off in **Settings › General**, or look yourself with
**Help › Check for Updates**.

### Development builds

To try changes before they are released, switch on **Settings › General › Development
builds**. txtPromto then follows every merge to `development`, about half an hour after
it, and tells you when a build is ready and when it is in place. Some of it may not work
yet. To install the newest one on Linux:

```sh
curl -fsSL https://github.com/afiq234/txtPrompto/releases/download/development-build/install.sh | sh -s -- --development
```

A development build follows development builds from the start. On Windows, take the
installer from the [development build](https://github.com/afiq234/txtPrompto/releases/tag/development-build).

## The best part

**You choose the AI.** Use the Claude, Codex or Grok command-line tool you are
already signed in to, add an API key, or run a model on your own computer with
Ollama or LM Studio. With a model that runs locally, the pages you ask about stay
on your machine.

## What it does

- **Opens what you read:** PDF, EPUB, Markdown, plain text, HTML, and images of
  pages (PNG, JPEG, WebP).
- **Helps with a passage:** select text, then Explain, Simplify, Define or
  Translate it, or ask your own question.
- **Helps with a page:** get a walkthrough, a summary, or a short quiz to check
  that you understood it.
- **Reads scans:** a vision model transcribes pictures of pages into text you can
  select and search. You can export the text as Markdown.
- **Is easy on the eyes:** four themes, from Daylight to Midnight, recolour the
  page too, PDFs included. The look can follow a light sensor, or the time of day
  if there isn't one.
- **Shows two pages at once:** side by side like an open book, for PDFs and scans, where
  the window has room (Ctrl+2, or the open book above the page).
- **Turns pages like paper:** a page folds over when you go to another one. Switch it off
  in **Settings › General**.
- **Draws a roadmap:** what to learn first in a book, and where it leads.
- **Edits PDFs:** change, add and mark text, in a copy. Your file is never changed.
- **Remembers:** each book keeps its conversations with the assistant.
- **Keeps you focused:** search, a table of contents, a clean text view and a
  full-screen focus mode.

## Connect a model

You can read without a model. To ask questions, set up one of these and pick it from
the menu under the question box.

| Choice | Runs through | Set up |
|---|---|---|
| Claude | Claude Code | Install it, then `claude auth login` |
| GPT (Codex) | Codex CLI | `npm i -g @openai/codex`, then `codex login` |
| Grok | Grok CLI | `npm i -g @xai-official/grok`, then `grok login` |
| Ollama | Your computer | Start it, then pull a model, such as `ollama pull qwen3-vl` |
| LM Studio | Your computer | Load a model and start its local server |
| Claude API | Web API | Set `ANTHROPIC_API_KEY`, or run `ant auth login` |
| OpenAI API | Web API | Set `OPENAI_API_KEY` |
| xAI API | Web API | Set `XAI_API_KEY` |

The menu lists each provider's models, with how hard the chosen one should think beside
them. Star the ones you use most, type to search every provider, or press Ctrl+1 to
Ctrl+9 for a model in the list.

Keys can also be in `~/.config/txtpromto/keys.env` (`%APPDATA%\txtpromto\keys.env` on
Windows), with lines like `OPENAI_API_KEY=...`. Make that file readable only by you.

Except with Ollama and LM Studio, the text or page image you ask about is sent to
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
- **General:** the loading animation (a running fox, a spinner, or none),
  opening the last book, and the language to translate into.

The font is Arial unless you choose another. Arial may not be shipped with other
programs, so where it is not installed the nearest font to it is used, such as
Liberation Sans, and the settings say so.

Every command is also in the menus and in the command palette (Ctrl+Shift+P).

## Useful shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Open a file |
| Ctrl+E | Explain the selected text |
| Ctrl+L | Jump to the question box |
| Ctrl+F | Search the book |
| Ctrl+J | Show or hide the assistant |
| Ctrl+T | Switch between the original page and clean text |
| Ctrl+2 | Show one page or two side by side |
| Ctrl+M | Open the roadmap |
| Ctrl+Shift+E | Edit a PDF |
| Ctrl+Shift+P | Every command |
| F11 | Focus mode |
| Hold Ctrl | Focus magnifier: enlarge what is under the pointer and blur the rest |

## Make it yours

Models, prompts, themes, light levels and shortcuts are plain TOML tables, so you
can change them without touching the code. Copy a file from
[`assets/tables`](assets/tables) into `~/.config/txtpromto/` on Linux or
`%APPDATA%\txtpromto\` on Windows, and edit it there.

For example, a new assistant button is a few lines in `assists.toml`:

```toml
[[row]]
id = "example"
label = "Give an example"
on = ["selection"]
context = "page"
prompt = "Give me one everyday example of this idea:\n\n{selection}"
```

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

## Contribute

You don't have to write Rust to help. Good places to start:

- **Try it and tell us.** [Open an issue](https://github.com/afiq234/txtPrompto/issues)
  about a bug, a book that displays badly, or something you wish it did.
- **Improve the prompts, themes or shortcuts.** They live in
  [`assets/tables`](assets/tables).
- **Add a model provider.** A server that speaks the OpenAI chat format needs only
  a new row in [`providers.toml`](assets/tables/providers.toml). Other kinds
  belong in [`src/ai`](src/ai).
- **Improve how files open.** PDF, EPUB and text handling is in
  [`src/doc`](src/doc).
- **Work on the interface.** It is in [`src/ui`](src/ui).
- **Help more people run it.** macOS support is missing today.

To send a change:

1. Fork the repository and create a branch from `development`.
2. Make your change, and add a test if it changes behaviour.
3. If readers will notice it, add a line at the top of the newest version in
   [`CHANGELOG.md`](CHANGELOG.md). The app shows it to them after the update.
4. Run `cargo test`. Add `-j2` if your computer is short on memory.
5. Open a pull request that says what changed and why.

For a large change, open an issue first so we can agree on the approach.

### Build it yourself

You need [Git](https://git-scm.com) and a current stable [Rust](https://rustup.rs). On
Ubuntu, also `sudo apt install libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev`.

```sh
git clone https://github.com/afiq234/txtPrompto.git
cd txtPrompto
cargo run --release -- tests/fixtures/tides.epub
```

`scripts/install-linux.sh` builds it and installs the result.

### Test it

`cargo test --workspace` runs everything, including the interface without a window.
On a computer with little memory add `-j2`. `cargo run -p promto-kit --example gallery`
shows the components. Set
`TXTPROMTO_SHOTS=folder` to save pictures of each step. To try one model from a
terminal: `cargo run --release --example ask -- claude`.

### Release a version

1. Raise `version` in `Cargo.toml` on `development`, and give it a section in `CHANGELOG.md`.
2. Merge `development` into `main`.

GitHub then tests it on Linux and Windows, installs, updates and removes it there, and
publishes the [release](https://github.com/afiq234/txtPrompto/releases). Installed copies
update themselves to it. A push to `main` with the same version releases nothing.

### How the code fits together

`State` is plain data. `update(state, action)` changes it and returns effects, and
`Runtime` carries those effects out. The interface only reads the state and sends
actions, so most behaviour can be tested without opening a window. The interface uses GPUI, and its
reusable components are in `crates/kit`. See
[docs/ui-architecture.md](docs/ui-architecture.md).

If txtPromto helps you read, a star helps other readers find it.
