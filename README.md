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

By default typed text lines up with the test letter for letter, so a missed or extra letter
shifts everything after it. With `--correction word` (or `correction = "word"` under `[input]`
in `config.toml`), space ends the word you are typing and moves on to the next one: skipped
letters count as missed, extra ones as extra, and the rest of the text still lines up.

> (!) Note: The program has a bug on windows.

## Download

You can find the precompiled linux, mac, and windows version in the repeases section.

## Install

You can install typetest by cloning it and running `cargo install`

```sh
git clone git@github.com:Zuramm/typetest.git
cargo install
```

## macOS app (experimental)

A native macOS app lives in `macos/`. It uses the same engine through the `typetest-ffi` crate
(UniFFI bindings) and requires Xcode and macOS 26 on Apple silicon. Started without arguments
it lists the [profiles](#profiles) from `config.toml` (⌘1 to ⌘9 start the first nine); given a
text file, or a word list plus `random <n>`, it runs a single test:

```sh
macos/scripts/run.sh
macos/scripts/run.sh sample/test.txt
macos/scripts/run.sh english-200.txt random 20
```

You can also open `macos/Typetest.xcodeproj` in Xcode and press Run. The scheme passes
`sample/test.txt` as its argument. The build phase runs `macos/scripts/build-rust.sh`, which builds
the Rust library and generates the Swift bindings into `macos/Generated`.

In the app, ⌫ deletes a letter and ⌥⌫ or Ctrl-W deletes a word. In a profile, ⏎ goes on to the
next test and Esc stops the profile; for a single test, ⌘R restarts and Esc quits. Profiles use
the whole `config.toml` plus their own overrides, and their tests are recorded in history (with
`client = 'macos'`). A single test only reads `[display]` (`pace_caret`, `hit_error_bar`) and
isn't recorded.

## Profiles

A profile is a practice routine that runs a series of tests, listed in `config.toml`. It is
either a shell command whose output is the test text, repeated until you cancel, or a Lua
script that decides each test from the results of the previous ones:

```toml
[[profiles]]
name = "German news"
id = "news"
command = "./generate-quote.js --quotes dewiki.txt --min-length 50 --max-length 300"
cwd = "~/Documents/typing"

[[profiles]]
name = "30 minutes"
script = "~/Documents/typing/profiles/thirty-minutes.lua"
```

```sh
typetest-tui --profile news
typetest-tui --profile 30-minutes
```

`--profile` takes a profile's `id`; without one, the id is the name in lower case with other
characters than letters and digits turned into `-` (the full name works too). The app shows
the names. History records the id, and the profile's saved state is kept under it.

With `minutes = 30` in its entry, a profile ends after the test in which 30 minutes of typing
(first to last keystroke of each test) are reached in that run. Pressing Esc ends it any time. Relative paths are relative to the config file's directory, and
commands run in `cwd` (by default the script's directory). A command's output may start with a
metadata header (`title:`, `language:`).

```lua
-- thirty-minutes.lua: random words until 30 minutes are typed today (days start at 4:00).
local words = typetest.read_lines("sets/english-200")

local function minutes_today()
  return typetest.history.summary{ since = typetest.history.day_start(4), completed = true }.minutes
end

while minutes_today() < 30 do
  typetest.status(("%d / 30 min"):format(minutes_today()))
  typetest.run{ text = typetest.random(words, 25), rules = { delete_word_on_mistake = true } }
end
```

The `typetest` table in scripts:

| Function | |
|---|---|
| `run{text, title, language, source, rules, requirements, pace_caret, hit_error_bar, standardize_typography, retry}` | Runs a test and returns `{outcome = "done" \| "failed", wpm, accuracy, consistency, duration, met_requirements, attempts}` (percent, seconds). Fields left out come from `config.toml`; `rules` and `requirements` take the keys of `[input]` and `[requirements]`. `retry = true` repeats the same test until it meets its requirements, `retry = 3` at most three times. |
| `typed_minutes()`, `minutes_limit` | Typing time of this run so far, and the profile's `minutes` (nil without one). |
| `status(text)` | Title of the following tests that set none. |
| `exec(command)` | Runs a shell command in the profile's directory and returns its output. A failing command is an error. |
| `read_lines(path)` | The file's non-empty lines. |
| `random(words, n)`, `permutate(words, combination, repetition)` | Test texts from a word list. |
| `weighted_random(items, weights, n)`, `shuffle(list)` | `n` items picked by weight (with repeats); a list in random order. |
| `state()` | A table saved for the profile and restored next time. |
| `history.path` | Path of the history database, e.g. to pass to generators (also `history_path()`). |
| `history.day_start(hour)` | Start of today as `os.time()`; before `hour` it is still yesterday. |
| `history.sessions{since, before, profile, title, client, outcome, completed, limit}` | Past tests, newest first, with `started_at`, `duration`, `wpm`, `accuracy`, `consistency`, `outcome`, `profile`, `title`, `language`, `text`, … All filters are optional; times are `os.time()` seconds. |
| `history.summary{...}` | `{tests, minutes, wpm, accuracy, consistency, best_wpm}` over the same filters. |
| `history.bigrams{recent = 10000, min_samples = 10, words}` | Per expected bigram of the latest keystrokes: `samples`, `errors`, `accuracy`, `speed` (ms), `frequency` (in `words`, or in the typed text), `struggle` and `impact`, highest impact first. |
| `query(sql, ...)` | Rows of a read-only query on the history database, for anything else. |
