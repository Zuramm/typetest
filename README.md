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
(UniFFI bindings) and requires Xcode and macOS 26 on Apple silicon. For now it is started from the
terminal with a text file, or a word list plus `random <n>`:

```sh
macos/scripts/run.sh sample/test.txt
macos/scripts/run.sh english-200.txt random 20
```

You can also open `macos/Typetest.xcodeproj` in Xcode and press Run. The scheme passes
`sample/test.txt` as its argument. The build phase runs `macos/scripts/build-rust.sh`, which builds
the Rust library and generates the Swift bindings into `macos/Generated`.

In the app, ⌫ deletes a letter, ⌥⌫ or Ctrl-W deletes a word, ⌘R restarts and Esc quits.
From `config.toml` the app reads only the `[display]` section for now: `pace_caret = 60` (or
`"requirement"` for the `min_wpm` requirement) and `hit_error_bar = "on"` (or `"core"`). Other
settings and history are not used yet.
