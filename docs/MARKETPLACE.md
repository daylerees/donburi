# Marketplace plan

Status: proposal. Nothing here is built.

A public git repository lists rices and says where to find them. The rices stay in their authors'
own repositories. There is no server, account system or database to run.

## An entry

One small file per rice, at `rices/<author>/<package>.toml`:

```toml
repository = "https://github.com/sam/quiet-forest"
commit = "7bbf89aa0c1d..."     # full hash: exactly what was reviewed
folder = "donburi"             # only if donburi.toml is not at the top
```

The commit is what makes this safe. An address alone would let a rice change after it was reviewed.
With a commit, everybody gets what the reviewer saw, and git itself checks the content.

The name, summary, tags, licence and pictures are not repeated here. They are read from the rice's
own `donburi.toml` at that commit, so they cannot disagree with it.

## What the index repository makes

After each merge, an automatic job reads every rice and publishes two things as a plain web page:

- `index.json`: all details needed to browse, search and filter, in one download.
- Small versions of the first picture of each rice.

So browsing contacts one place, works while an author's host is down, and does not tell every author
who is looking. The full rice comes from the author's repository only on import.

## Listing a rice

1. The author fills in the details and pictures (done: `Edit details`).
2. `donburi publish` checks the package, looks for private things, makes sure the commit is public,
   and writes the entry. It shows the text. It never posts anything by itself.
3. The author opens a pull request with that file.
4. Automatic checks run: `donburi check --publish`, the privacy search, size limits, the id matches
   the path, and the author controls the repository. They never run anything from the rice, and have
   no access to secrets.
5. The checks list every script and startup line, and what changed since the last listed version.
6. A person reads that and merges.

A new version is the same request with a new commit. That is deliberate: updates run on people's
computers too, so they get the same look as the first version.

## Rules

- Needs a `donburi.toml`, a licence and a picture. Plain dotfiles can still be imported by address.
- Only somebody who controls the repository may list it.
- The first to list `author/package` keeps it. `author` must match the owner of the repository.
- Work by others is credited with `based-on` and `assets`.

## In Donburi

- **Browse** in the window, and `donburi search`: by words, compositor, light or dark, tags.
- Import goes through the same review page as now. Listed does not mean safe, and it says so.
- `donburi import sam/quiet-forest` works by name.
- **Updates**: Donburi compares listed commits with imported ones, and says when there is a newer one.
- The address of the index is a setting, and there can be several, so anyone can run their own.

## When something goes wrong

- **Harmful rice**: its entry moves to `removed/` with a reason. Donburi warns those who have it.
- **Repository or commit gone**: a weekly job marks it unavailable. It returns by itself.
- **Reports**: issues on the index repository, with a private address for security problems.

## Limits

- Review by people does not scale without help, and can miss things.
- An author who rewrites history can make a listed commit disappear. Keeping copies would fix that,
  but means storing other people's work.
- Ratings and download counts need a server. They are left out.

## Order of work

1. Entry format with a checker in `donburi-core`, and fetching an exact commit. Tested so far on
   GitHub, GitLab and SourceHut. Codeberg was down when tried.
2. The job that makes `index.json` and the small pictures, tried on a local index.
3. `search`, import by name, and newer-version notices.
4. Browse page in the window.
5. `donburi publish`.
6. Making the repository public, with its rules, review guide and first rices.

Steps 1 to 5 need nothing online. Step 6 is the first that others can see.

## To decide

1. Where the index lives: GitHub is where most ricers are, and runs the checks for free. Rices can
   be on any host.
2. Whether small pictures may be kept by the index, or are loaded from each author.
3. Whether every new version is read by a person, or only those that change something that runs.
