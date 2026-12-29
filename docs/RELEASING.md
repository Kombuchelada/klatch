# Releasing Klatch

A release is a `v<version>` tag. Pushing one runs
[the release workflow](../.github/workflows/release.yml), which builds and tries the packages and
the Flatpak, publishes them as one GitHub release, and has the package repositories rebuilt.

1. Set the version in `Cargo.toml`, the one place it is written, and run `cargo check` so that
   `Cargo.lock` follows.
2. Give the version its section in `CHANGELOG.md`, `## [<version>] - <date>`, and a `<release>` in
   `data/io.github.kombuchelada.klatch.metainfo.xml`. The release's notes are that section.
3. If the app looks different, run `scripts/pictures` and `scripts/social-preview`. The latter's
   picture is also the repository's social preview, which GitHub only takes by hand: Settings >
   General > Social preview.
4. Merge that to `main`, with CI green.
5. Try the release without publishing: `gh workflow run release.yml`.
6. Tag and push: `git tag v<version> && git push origin v<version>`.
7. Check that [Kombuchelada/packages](https://github.com/Kombuchelada/packages/actions) published.
   The workflow starts that by itself if the repository has the secret `PACKAGES_REPO_TOKEN`, a
   fine-grained token with Actions (read and write) on `Kombuchelada/packages`. Without it, run
   `gh workflow run publish.yml --repo Kombuchelada/packages`.

The packages are not signed here. Kombuchelada/packages signs them as it puts them in its
repositories.
