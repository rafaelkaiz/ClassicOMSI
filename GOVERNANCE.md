# Governance

ClassicOMSI is an independent, unofficial fork of
[openOMSI](https://github.com/openOMSI-org/openOMSI). It is maintained by
[@rafaelkaiz](https://github.com/rafaelkaiz) and is not run, reviewed or endorsed by the openOMSI
organization.

## What gets in

Compatibility with the original OMSI 2 and stability come first:

1. A map, bus or script behaves as it does in `Omsi.exe`. Where the two differ, `Omsi.exe` is right.
2. A change does not alter the look of the world beyond what OMSI 2 draws, unless the player
   switches it on.
3. A change that makes the game less stable or slower is not taken for a new feature's sake.

Changes go through a pull request with its checks green. Fixes that are useful to openOMSI too are
best proposed there as well.

## openOMSI's changes

New versions of openOMSI are merged into `main`, keeping their authors and history, when they fit
the goals above. The pull requests of openOMSI that ClassicOMSI carries before openOMSI has merged
them are listed in the [README](README.md#changes-over-openomsi).

## Releases

The maintainer publishes a beta by hand (**Actions → Release → Run workflow**) and promotes it once
it has been tested: see [docs/VERSIONING.md](docs/VERSIONING.md). Security problems are reported
privately: see [SECURITY.md](SECURITY.md).
