# The interface: reusable parts and clean lines between them

This is the report on the move from egui to GPUI. It says how the code is
divided, what can be used again and where, and what keeps it that way.

![The home screen](images/home.png)

## In short

- The program has three layers. Each one knows only the layers below it.
- 18 components live in their own crate, `crates/kit`. That crate cannot see
  txtPromto, so any GPUI program can use them.
- What the program does (menus, commands, settings, themes) is decided in code
  that has never heard of GPUI. The next change of toolkit would leave it alone.
- Two of these lines are checked by the build or by a test, not by good
  intentions.

## The layers

```
┌──────────────────────────────────────────────────────────────┐
│ src/ui        Views. Read the state, dispatch actions.       │
│   title_bar  toolbar  sidebar  reader  assistant  settings … │
└───────┬───────────────────────────────────┬──────────────────┘
        │ uses                              │ uses
┌───────▼──────────────────┐   ┌────────────▼──────────────────┐
│ crates/kit               │   │ The core (rest of src)        │
│ Components. Plain values │   │ State, Action, update, menu,  │
│ in, callbacks out.       │   │ command, runtime, doc, ai     │
│ Depends on: gpui-kit     │   │ Depends on: no toolkit        │
└──────────────────────────┘   └───────────────────────────────┘
```

The kit and the core do not know about each other. Only `src/ui` knows both,
and its job is to translate between them.

### How one click travels

1. A view calls `act(&model, Action::…)`. That is all it can do; it has no way
   to change the state itself other than through an action.
2. `update(&mut State, Action) -> Vec<Effect>` changes plain data and returns
   what should happen outside. It opens no files and no windows.
3. `Runtime` carries out effects: threads, files, models. Things only a window
   can do, such as the clipboard, come back as a `HostRequest`.
4. `AppModel` tells GPUI that the state changed, and the views draw again.

`src/ui/model.rs` (112 lines) is the only place where these meet. Views hold the
model, not each other, except the shell, which places them in the window.

## What can be reused

"Used" counts calls in `src/ui` today.

| Component | What it is | Used |
|---|---|---|
| `icon`, `icon_button` | Any Lucide icon; a square button with a hint and a spoken name | 23, 12 |
| `chip`, `chip_on`, `primary` | The small button, the same on a surface with its own colours, the main button | 11, 2, 2 |
| `Row` | A line with icon, title and note: recent books, chapters, models | 4 |
| `Swatch` | A colour, or a small page, to choose by looking | 3 |
| `SliderRow` | Label, slider and value; the settings and the look panel share it | 4 |
| `card`, `quote`, `modal`, `veil` | Things other things sit on, or under | 3, 1, 4, 2 |
| `Toast`, `EmptyState` | A passing message; what to show where there is nothing | 1, 2 |
| `Loader` | The running fox, a spinner, or stillness | 6 |
| `MenuBar` | Click to open, then move with pointer or arrows | 1 |
| `split` | An edge between two panels that can be dragged | 2 |
| `TextBlock` | Shaped text that can say which letter is under the pointer | 2 |
| `Palette`, `font::resolve` | Colours and type for all of them; the nearest installed font | all |

Three habits make them reusable:

- **Plain values in, callbacks out.** `Row::new(id, title).on_click(…)` does not
  know whether it is a chapter or a model.
- **One source of colour.** Components read `Palette`. `Palette::apply` also
  colours the stock GPUI Kit components, so everything changes together.
- **Data where others would have code.** `MenuBar` asks a function for its
  entries each time it opens. It has no idea what "Open File" means.

To see them with no application behind them:

```
cargo run -p promto-kit --example gallery
```

To use them elsewhere, depend on `promto-kit`, build a `Palette`, and `apply` it.

## The roadmap stands apart

`crates/roadmap` turns text into a map and does not depend on the app. One file,
`src/ui/roadmap.rs`, connects the two.

| If this is wrong | Look in | Try it alone |
|---|---|---|
| Which text is sent, or how it asks | `brief.rs`, `prompts/` | `cargo test -p promto-roadmap --no-default-features` |
| An answer that is not understood | `mermaid.rs` | the same |
| Topics overlap or sit oddly | `layout.rs` | the same |
| Looks, dragging, zoom | `view/` | `cargo run -p promto-roadmap --example demo -- map.mmd` |
| The model, the text, saved maps | `src/ui/roadmap.rs` | `cargo test --test ui roadmap` |
| Side by side, tabs, dragging them | `src/ui/panes.rs` | `cargo test --test ui tabs` |

The model picker is `src/ui/picker.rs`. What it lists comes from each provider's `probe` in
`src/ai`, and from `providers.toml` until that has answered. The marks in `assets/providers` are from
[Simple Icons](https://simpleicons.org) (CC0) and belong to their owners.

"Copy as Mermaid" in the app gives the text of a map, to save as `map.mmd` and look at in the demo.

## What the separation buys

**The menus exist once.** `assets/tables/menus.toml` lists them, `src/menu.rs`
turns them into entries with a label, a tick and a state, and `src/ui/keys.rs`
hands them to `MenuBar`. The menus, the shortcuts, the command palette and the
toolbar all read the same `Cmd`, so a command cannot be ready in one place and
grey in another.

![The File menu](images/menus.png)

**The settings are one kind of action.** Every setting is a `Preference`. The
window, the menus and the look panel send the same ones, so there is one rule
for each and one place to save them.

**The background cannot touch the book.** `State::backdrop()` decides the
colour behind the book and `State::theme()` decides the page. The background
setting is read only by the first, and pages are drawn only from the second. A test changes the background and compares the page
before and after, pixel by pixel.

![A background around an unchanged page](images/background.png)

**Tests need no window.** The core is tested as plain functions. The interface
is tested by drawing it in memory, clicking, typing, and reading the state.

## What keeps it this way

| Rule | What enforces it |
|---|---|
| The kit does not know the application | Cargo: `promto-kit` does not depend on `txtpromto` |
| The core does not know a toolkit | The test `nothing_below_the_interface_knows_a_toolkit` |
| Views change state only through actions | Convention, helped by `act` and `on_click` |

## Adding something

| To add | Change |
|---|---|
| A menu entry for an existing command | One word in `menus.toml` |
| A command | `Cmd` in `action.rs`, its label in `command.rs`, its effect in `update.rs`. The palette has it at once. |
| A setting | A field in `Settings`, a `Preference`, one row in `ui/settings.rs` |
| A theme, a model, an assistant button | One row in a table; no code |
| A component | A file in `crates/kit`, and a place in the gallery |

## What is not ideal

- `src/ui/reader/mod.rs` is 730 lines. Measuring (`geometry`), text layout
  (`flow`) and controls (`bars`) are already apart, but scrolling, pictures and
  the pointer still share one file, because each needs the others in every frame.
- `AppModel::state` is public, so the third rule above rests on habit. Two
  places use that: the reader takes a pending scroll and fills a cache.
- The kit has the shape of a library but has one user. Expect its names to
  settle only when a second program uses it.

## Installers and updates

| What | Where |
|---|---|
| Looking for, downloading and starting an update | `src/upgrade.rs` |
| When to look, and what the reader sees | `update.rs`, by `Phase` in `state.rs` |
| The Windows installer | `packaging/windows.nsi` |
| The Linux installer, archive and package | `packaging/install.sh`, `packaging/linux.sh` |
| Trying all of it on real systems, and releasing | `packaging/test-*`, `.github/workflows/build.yml` |

An update runs the same installer a person would. The app checks the size and SHA-256 from
the release's `latest.json` first.
