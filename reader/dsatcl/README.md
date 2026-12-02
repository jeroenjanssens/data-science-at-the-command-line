# dsatcl: Data Science at the Command Line in your terminal

```console
$ uvx dsatcl
```

`dsatcl` lets you read *Data Science at the Command Line* by Jeroen Janssens
(O'Reilly) in your terminal, with the same colors as
[the website](https://dsatcl.jeroenjanssens.com). The book is inside the
program, so it works offline. Install it with `uv tool install dsatcl` (or
`pipx install dsatcl`). It's also in the book's Docker image,
`datasciencetoolbox/dsatcl2e`.

- `yc` copies the commands of a code block; `s` sends them to another tmux
  pane or to a terminal inside the reader (`Space t`), which runs the Data
  Science Toolbox in Docker or a shell on your machine.
- `Space e` shows the outline, `Ctrl-p` searches the whole book, `K` shows a
  footnote, `f` labels the links on screen.
- `Space c` switches between your terminal's colors and the book's, `Space l`
  between light and dark, `Space k` between code blocks with a background or
  a border.
- `Space o` opens other free books made with Quarto, like R for Data Science.
- Press `?` for all keys.

```console
$ dsatcl -c 5                 # open chapter 5
$ dsatcl cat 5 | less -R      # print chapter 5
$ dsatcl commands 5           # every command of chapter 5
$ dsatcl search jq            # search the book
$ dsatcl tool jq              # look up a tool
$ dsatcl data                 # download the data files
$ dsatcl docker               # the docker command for the Data Science Toolbox
```

`dsatcl` is [tomes](https://pypi.org/project/tomes/), a reader for any book
made with Quarto, with this book built in.

The code is MIT licensed. The book is licensed under CC BY-NC-ND 4.0.
