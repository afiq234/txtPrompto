<p align="center">
  <img src="assets/icon/icon-256.png" width="128" alt="txtPromto icon">
</p>

<h1 align="center">txtPromto</h1>

<p align="center">
  <b>Read anything. Ask about what you don't understand, right beside the page.</b>
</p>

<p align="center">
  <a href="#try-it">Try it</a> ·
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
- **Remembers your sessions:** each book keeps its past conversations. Open one from
  the clock button to carry on, or lock it so it stays as it is.
- **Reads scans:** a vision model transcribes pictures of pages into text you can
  select and search. You can export the text as Markdown.
- **Is easy on the eyes:** four themes, from Daylight to Midnight, recolour the
  page too, PDFs included. The look can follow a light sensor, or the time of day
  if there isn't one.
- **Keeps you focused:** search, a table of contents, a clean text view and a
  full-screen focus mode.

## Try it

There are no ready-made downloads yet, so you build it from source. You need
[Git](https://git-scm.com) and a current stable [Rust](https://rustup.rs).
The first build takes several minutes.

```sh
git clone https://github.com/afiq234/txtPrompto.git
cd txtPrompto
cargo run --release
```

To open a file straight away, try the sample book:

```sh
cargo run --release -- tests/fixtures/tides.epub
```

**On Linux**, you can also add it to your apps list and desktop:

```sh
scripts/install-linux.sh
```

Run `scripts/install-linux.sh --uninstall` to remove it.

The PDF library is included for 64-bit Intel and AMD computers (x86_64).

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

Except with Ollama and LM Studio, the text or page image you ask about is sent to
that provider.

## Useful shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Open a file |
| Ctrl+E | Explain the selected text |
| Ctrl+L | Jump to the question box |
| Ctrl+F | Search the book |
| Ctrl+J | Show or hide the assistant |
| Ctrl+T | Switch between the original page and clean text |
| F11 | Focus mode |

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
- **Help more people run it.** Packaged downloads and macOS support are both
  missing today.

To send a change:

1. Fork the repository and create a branch from `main`.
2. Make your change, and add a test if it changes behaviour.
3. Run `cargo test`. Add `-j2` if your computer is short on memory.
4. Open a pull request that says what changed and why.

For a large change, open an issue first so we can agree on the approach.

### How the code fits together

`State` is plain data. `update(state, action)` changes it and returns effects, and
`Runtime` carries those effects out. The interface only reads the state and sends
actions, so most behaviour can be tested without opening a window.

If txtPromto helps you read, a star helps other readers find it.
