# Bundled with the app

`lilypond.tar.gz` goes here: [LilyPond](https://lilypond.org), which draws the sheet music, for the platform
being built. `npm run lilypond` gets it (`npm run dev` and `npm run build` do that by themselves); it isn't in
git.

LilyPond is a separate program under the GNU GPL, version 3 or later. Pulsar runs it unchanged. The archive is
its official build without the tools Pulsar doesn't use, with its licences in `licenses/`. Its source code is at
<https://gitlab.com/lilypond/lilypond/-/releases/v2.26.0>.
