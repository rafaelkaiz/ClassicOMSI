# How Omsi.exe chooses a texture's resolution

Read in Omsi.exe (OMSI 2, 32 bit) with a disassembler. Addresses are those of the file as
loaded at `0x400000`. What is not settled is listed at the end.

ClassicOMSI does not do this yet: it loads every texture whole and only makes far ones
smaller when the video memory runs short (`docs/ADAPTIVE_TEXTURE_RESIDENCY.md`). It reads
`[tex_detail_factor]` and uses it for nothing.

## Two states per texture

The texture manager keeps a list of records of `0x68` bytes. Of each:

| Offset | Size | Meaning |
|---|---|---|
| `+0x00`, `+0x02` | word | width and height the texture is created with |
| `+0x28` | string | file name |
| `+0x2C` | byte | what is loaded: 0 nothing, 1 reduced, 2 whole |
| `+0x2D` | byte | what is asked for: 0 nothing, 1 reduced, 2 whole |
| `+0x30` | dword | not read yet (a request is not made while it is above 0) |
| `+0x36` | word | a counter compared with 600 (see below) |

## Who asks for which

Every use of a texture while drawing goes through `0x7F97xx`..`0x7F9A98`. A global byte
(`0x8626EA`, through the pointer at `0x859298`) says which of the two the current draw needs:

- 1, reduced is enough;
- 0, the whole texture is needed.

If what is loaded is less than that (`+0x2C` below 2 when whole is needed, below 1 when
reduced is enough), `+0x2D` is set to 1 or 2 and the load is started (`0x7F891C`, at once or
on the loader thread).

The byte is set by the caller. For an object's model (`0x5FE63D`..`0x5FE659`) it is 1 when
the object's own mark `+0x18` is set, or when another global (`0x859200`) is set; else 0.

### The object's mark

The mark is written by the routine that measures an object for drawing (`0x5FDD2C`, the one
that also picks the level of detail with `0x5EF910`), at `0x5FDF04`..`0x5FDF1D`:

    mark = screen_size / tex_detail_factor < 0.5

`screen_size` is the object's size on the screen as that routine measures it (`+0x14`, the
value the `[LOD]` thresholds are compared with), `tex_detail_factor` the model's
`[tex_detail_factor]` (model `+0xA4`, read at `0x5F01BF`; `[detail_factor]` is `+0xA8`). The
constant 0.5 is the float at `0x5FDF3C`.

Scenery objects, vehicles and people are all measured by this routine.

### The other global

`0x859200` is set to 1 at `0x6F56E0` and back to 0 at `0x6F6D42`, a stretch of the main
loop after its step "P.TL: 12". Everything drawn in that stretch asks for reduced textures.
Which pictures are drawn there has not been read.

## What "reduced" loads

In the loader (`0x7F891C`):

1. If the option `[texture_uselow]` is on (byte `0x862858`), or the record asks for reduced
   (`+0x2D` = 1), the name `<file>_#low<ext>` is made (`0x7F89A7`..`0x7F8A34`, the string
   `_#low` at `0x7F9358`). If that file exists it is loaded in place of the file itself; else
   the file itself.
2. If the record asks for reduced, the width and the height are each limited to 256
   (`0x7F8D21`..`0x7F8DAA`) before the texture is created from the file with that size.

So a reduced texture is at most 256 texels a side, taken from the `_#low` file where there is
one. OMSI 2 comes with about 29 400 such files (27 358 under `Sceneryobjects`, 1 792 under
`Vehicles`, 211 under `Splines`, 64 under `Texture`, none under `Humans`).

## Not settled

- The counter at `+0x36`: at `0x7F9945` a texture loaded whole whose counter is above 600 is
  asked for again with what the current draw needs. Probably how a whole texture goes back
  to reduced; who counts, and in what unit, has not been read.
- `[texmemlimit]` ("max. memory for high-res textures", float at `0x862878`): only its
  reading, its writing and the options dialog were found. Where the manager uses it has not.
- Which draws happen while `0x859200` is set.
- `[no_multithreading_texload]` and the per-frame time for loading were not looked at.
