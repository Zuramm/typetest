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
