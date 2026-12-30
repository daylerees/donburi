# The pantry

A pantry is a public git repository that lists rices and says where to find them. The rices stay in
their authors' own repositories, and are free. There is no server, account system or database.

Donburi looks in [donburi-pantry](https://github.com/daylerees/donburi-pantry) unless told
otherwise. `pantry/` in this repository holds the files to start another.

## An entry

One small file per rice, at `rices/<author>/<package>.toml`. See the
[reference](reference/pantry.md).

```toml
repository = "https://github.com/sam/quiet-forest"
commit = "7bbf89aa0c1d..."     # full hash: exactly what was reviewed
folder = "donburi"             # only if donburi.toml is not at the top
```

An address alone would let a rice change after it was reviewed. With a commit, everybody gets what
the reviewer saw, and git itself checks the content. The name, summary, licence and pictures are
read from the rice's own `donburi.toml` at that commit, so they cannot disagree with it.

## The list

After each merge, a job runs `donburi pantry build` and puts the result on the `published` branch:
`catalog.json` with everything needed to search, and a small version of each rice's first picture.
Donburi fetches that branch with git, so any git host will do, and no website is needed.

Browsing contacts only the pantry. It works while an author's host is down, and does not tell every
author who is looking. The rice itself is fetched from its author only to look inside it.

## Listing a rice

1. The author puts the package in a public repository: `donburi export <name> --folder <folder>`.
2. `donburi publish` fetches it again as a stranger would, checks it, looks for private things, and
   prints the entry. It sends nothing.
3. The author opens a pull request with the entry.
4. `donburi pantry check` fetches the rice, checks it, and describes what would run. For a new
   version it shows what is new or changed among that. It runs nothing from the rice, and the job
   has no secrets.
5. A person reads that and merges, for every version. Updates run on people's computers too.

Rules: a `donburi.toml`, a licence and a picture are needed. On GitHub, GitLab, Codeberg and
SourceHut the `author` must be the owner of the repository. Reviewers check other hosts by hand.

## In Donburi

- Importing from a pantry shows what is inside first, like any import.
- Donburi remembers the pantry and commit, and says when the pantry has another version. The window
  looks once a day, and only if something came from a pantry.
- There can be several pantries. `main:sam/moss` says which one is meant.

## When something goes wrong

- **Harmful rice**: its entry moves to `removed/` with a reason. It can no longer be imported, and
  Donburi warns everybody who has it, however they got it.
- **Repository or commit gone**: a weekly job marks it as unavailable. It returns by itself.

## Limits

- Review by people needs people, and can miss things.
- An author who rewrites history can make a listed commit disappear. Keeping copies would fix that,
  but means storing other people's work.
- Ratings and download counts need a server, so there are none.

## Starting another

Put the contents of `pantry/` in a new repository. Require a review and a passing check for `main`,
and turn on private vulnerability reports. People add it with `donburi pantry add <name> <address>`.
