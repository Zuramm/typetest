# Typetest

Test your typing in the terminal. Heavily inspired by [Monkey Type](https://monkeytype.com/) and [Ngram Type](https://ranelpadon.github.io/ngram-type/). 
The program doesn't use a fullscreen UI like [TUI](https://docs.rs/tui/latest/tui/), but rather uses [console codes](https://man7.org/linux/man-pages/man4/console_codes.4.html) to overlap your typing with the test.
You have to supply the word sets via a pipe where each word is on a seperate line. 
Pipe text directly for a verbatim test, or use the `random` subcommand to pick words from a word set.

For example if the file `english-200.txt` contains the 200 most common english words sorted by frequency. You can test using all 200 words like this:
```sh
cat engligh-200.txt | typetest random 20
```
Or if you only want to test using the first 50 words: (Note: This makes sense with sets sorted by frequency)
```sh
head -n 50 english-200.txt | typetest random 20
```

You can set minimum wpm (speed), accuracy or consistency. For example
```sh
head -n 50 english-200.txt | typetest --min-wpm 40 --min-accuracy 100 random 20
```

Consistency is how evenly the time per character holds: the standard deviation σ of the
logarithms of the gaps between keystrokes, turned into a score from 100 (even) down to 0 by
`kogasa(√(e^σ² − 1))` (Monkeytype's `kogasa`). Only gaps that end at a correctly typed
character count, not those next to a deletion, and only from 50 ms (shorter is two keys
pressed almost together) to 2 s.

By default typed text lines up with the test letter for letter, so a missed or extra letter
shifts everything after it. With `--correction word` (or `correction = "word"` under `[input]`
in `config.toml`), space ends the word you are typing and moves on to the next one: skipped
letters count as missed, extra ones as extra, and the rest of the text still lines up.

> (!) Note: The program has a bug on windows.

## Download

Precompiled `typetest-cli` and `typetest-tui` binaries for Linux (x86_64, static musl), macOS
(Apple Silicon and Intel) and Windows (x86_64) are attached to each release on the releases
page. The Windows build is untested.

## Install

Clone the repository and run the install script of the client you want. Both build with
`cargo install` into Cargo's bin directory (`~/.cargo/bin` unless `CARGO_INSTALL_ROOT` is set):

```sh
git clone git@github.com:Zuramm/typetest.git
typetest/scripts/install-cli.sh   # typetest-cli, the inline terminal client
typetest/scripts/install-tui.sh   # typetest-tui, the fullscreen client
```

## macOS app (experimental)

A native macOS app lives in `macos/`. It uses the same engine through the `typetest-ffi` crate
(UniFFI bindings) and requires Xcode and macOS 26 on Apple silicon. Started without arguments
it shows the [practice library](#practice-library) from `config.toml`: pick a profile, which fills in
source, generator, drill and their parameters, change any of them for this start, and press ⏎
(⌘1 to ⌘9 start the first nine profiles as they are). Parameters a drill sets itself are hidden.
Given a text file, or a word list plus `random <n>`, it runs a single test:

```sh
macos/scripts/run.sh
macos/scripts/run.sh sample/test.txt
macos/scripts/run.sh english-200.txt random 20
```

To install it, `macos/scripts/install.sh` builds the Release configuration and copies
`Typetest.app` into `/Applications` (or the directory given as its argument), replacing an
installed one.

You can also open `macos/Typetest.xcodeproj` in Xcode and press Run. The scheme passes
`sample/test.txt` as its argument. The build phase runs `macos/scripts/build-rust.sh`, which builds
the Rust library and generates the Swift bindings into `macos/Generated`.

Settings (⌘,) edit `config.toml`: the test settings, and profiles, sources, generators and
drills. Changes are saved right away (entries with Save), keeping the file's comments and
formatting, and a change that would make the config invalid is refused. In a profile, a ticked
option is saved in the profile; unticked, the test setting applies. Ids are set when an entry is
created. Edits made in an editor show up when you come back to the app.

In the app, ⌫ deletes a letter and ⌥⌫ or Ctrl-W deletes a word. In a run, ⏎ goes on to the
next test and Esc stops it; for a single test, ⌘R restarts and Esc quits. Runs use the whole
`config.toml` plus the profile's options, and their tests are recorded in history (with
`client = 'macos'`). A single test only reads `[display]` (`pace_caret`, `hit_error_bar`) and
isn't recorded.

## Practice library

`config.toml` can describe what to practise in four pieces that fit together:

- **Sources** are text files with one entry (word, n-gram, sentence) per line, with a
  `language` and a `category` such as `words`, `ngrams` or `sentences`.
- **Generators** are Lua scripts that turn a source into a suite of tests. `accepts` lists the
  source categories they take (all when left out) and `produces` gives them a category of
  their own. `random` (`count` random entries) and `verbatim` (all entries in order) are
  built in.
- **Drills** are optional Lua scripts that run tests with their own logic, like a ladder that
  gets harder after every passed round. `accepts` lists the generator categories they take
  (`"*"` or left out: any), and `drives` the generator parameters they set themselves.
- **Profiles** bundle a source, generator, drill, parameters and test options under a name.

```toml
[library]
dir = "~/Documents/typing"   # relative paths start here, and scripts run here

[[sources]]
id = "bigrams"
name = "Bigrams"
language = "en"
category = "ngrams"
file = "sets/bigrams"

[[generators]]
id = "permutation"
name = "Permutation"
accepts = ["ngrams", "words"]
produces = "permutation"
script = "generators/permutation.lua"
[generators.parameters]
n = { type = "integer", default = 50, min = 10, max = 200 }
c = { type = "integer", default = 3, min = 2, max = 10 }
r = { type = "integer", default = 1, min = 1, max = 3 }

[[drills]]
id = "permutation-ladder"
name = "Permutation ladder"
accepts = ["permutation"]
drives = ["n", "c", "r"]
script = "drills/permutation-ladder.lua"

[[profiles]]
name = "Bigram permutations"
id = "bigrams"
source = "bigrams"
generator = "permutation"       # default: random
drill = "permutation-ladder"    # optional
args = { n = 100 }              # generator parameters; drill_args for the drill's
requirements = { min_wpm = 40, min_accuracy = 100 }
# also: title, rules (the keys of [input]), pace_caret, hit_error_bar, standardize_typography
```

Parameters are `integer`, `number` (both with optional `min`/`max`), `boolean` or `choice`
(with `options`), each with a `default`. The config is checked when it loads: unknown ids,
pieces that don't fit, missing driven parameters and arguments out of range are errors.

```sh
typetest-tui --profile bigrams
typetest-tui --source en-10k --generator weighted --arg count=40
typetest-tui --profile consistency --drill-arg start=60 --timer 15
```

Flags override the profile, and `--help` lists the library. `--profile` takes a profile's
`id`; without one, the id is the name in lower case with other characters than letters and
digits turned into `-` (the full name works too). History records the source, generator,
drill, profile and suite of every test, and a drill's saved state is kept under the profile's
id. `--timer 15` ends the run after the test in which 15 minutes of typing (first to last
keystroke of each test, without pauses over 2 s) are reached, whatever the drill would do next. Esc ends it any time.

Without a drill, each suite runs from top to bottom, every test repeated until it meets its
requirements, and then the next suite is generated.

### Generators

A generator script gets the globals `source` (`id`, `name`, `language`, `category`, `file`,
and `list`, the file's entries, read on first use) and `args` (its parameters). It returns
the test text, or a suite with an optional title for its tests:

```lua
-- generators/permutation.lua: the first n entries, shuffled into chunks of c, each repeated r times.
local head = {}
for i = 1, math.min(args.n, #source.list) do head[i] = source.list[i] end
return {
  title = ("%s n%d c%d r%d"):format(source.name, args.n, args.c, args.r),
  tests = typetest.permutate(head, args.c, args.r),   -- texts, or {text = ..., title = ...}
}
```

### Drills

A drill script gets `source`, `args` (its own parameters) and `generator(args, source)`, which
returns a suite; both arguments are optional and override the run's. It runs tests with
`typetest.run` and ends the run when it returns; a string it returns is shown as the reason.

```lua
-- drills/permutation-ladder.lua (shortened)
local state = typetest.state()
state.n, state.c, state.r = state.n or 50, state.c or 3, state.r or 1
while state.n <= 200 do
  local passed = true
  for _, test in ipairs(generator({ n = state.n, c = state.c, r = state.r }).tests) do
    if not typetest.run(test).met_requirements then passed = false break end
  end
  if passed then advance(state) end
end
return source.name .. " done!"
```

Pass a suite's tests to `typetest.run` as they are (fields can be added), so the title shows
the position in the suite and history records it.

The `typetest` table in scripts:

| Function | |
|---|---|
| `run{text, title, language, source, rules, requirements, pace_caret, hit_error_bar, standardize_typography, retry}` | Drills only. Runs a test and returns `{outcome = "done" \| "failed", wpm, accuracy, consistency, duration, met_requirements, attempts}` (percent, seconds). Fields left out come from the run's settings; `rules` and `requirements` take the keys of `[input]` and `[requirements]`. `retry = true` repeats the same test until it meets its requirements, `retry = 3` at most three times. |
| `typed_minutes()`, `timer` | Typing time of this run so far, and its `--timer` in minutes (nil without one). |
| `status(text)` | Title of the following tests that have none. |
| `exec(command)` | Runs a shell command in the library directory and returns its output. A failing command is an error. |
| `read_lines(path)` | The file's non-empty lines. |
| `random(words, n)`, `permutate(words, combination, repetition)` | Test texts from a word list. |
| `weighted_random(items, weights, n)`, `shuffle(list)` | `n` items picked by weight (with repeats); a list in random order. |
| `state()` | A table saved for the profile (or the drill and source) and restored next time. |
| `history.path` | Path of the history database, e.g. to pass to commands (also `history_path()`). |
| `history.day_start(hour)` | Start of today as `os.time()`; before `hour` it is still yesterday. |
| `history.sessions{since, before, profile, source, generator, drill, suite, title, client, outcome, completed, limit}` | Past tests, newest first, with `started_at`, `duration`, `wpm`, `accuracy`, `consistency`, `outcome`, `profile`, `source`, `generator`, `drill`, `suite`, `suite_title`, `title`, `language`, `text`, … All filters are optional; times are `os.time()` seconds. |
| `history.summary{...}` | `{tests, minutes, wpm, accuracy, consistency, best_wpm}` over the same filters. |
| `history.bigrams{recent = 10000, min_samples = 10, words}` | Per expected bigram of the latest keystrokes: `samples`, `errors`, `accuracy`, `speed` (ms), `frequency` (in `words`, or in the typed text), `struggle` and `impact`, highest impact first. |
| `query(sql, ...)` | Rows of a read-only query on the history database, for anything else. |
