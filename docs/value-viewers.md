# Images, bytes and shapes in the value panel

Status: **built on 2026-11-30**, in one stack, #755 and the seven layers above it; the
manual's section is [Query consoles › Results](../book/src/consoles.md#results), and the
departures from this plan are in the roadmap's demo note. Planned on 2026-11-29 (W19a), its
twelve open questions answered on 2026-11-30 as proposed. The
[roadmap](roadmap.md#well-rounded-track) tracks it as W19 in the well-rounded track. Fourth in
the competitor-gap review of 2026-11-25 ([comparison](comparison.md), gap 4), after server
activity (W15), searching data (W16), dump and restore (W17) and users beyond PostgreSQL (W18).

A `users` table has an `avatar` column, and someone wants to see whose photo is broken. An
`attachments` table holds PDFs and a support ticket names one by id. A cache table keeps
compressed blobs, and the first bytes say whether they are gzip or zstd. A `stores` table has a
PostGIS `location`, and a delivery is going to the wrong town. Today DbRover shows all of these
as a string of hex: the whole value for a PostgreSQL `bytea`, the first 64 bytes for SQLite,
MySQL, DuckDB and SQL Server, and `<blob, 48213 bytes>` past that. A PostGIS point is
`0101000020E6100000…`. The [value panel](../book/src/consoles.md#results) beside the grid, which
already shows JSON as a tree and XML indented, shows that same text.

W19 makes the value panel show what a value is: **an image as a picture**, **any other bytes in
a hex view** with offsets and their text beside them, and **a geometry as a shape**, drawn on
plain axes with nothing fetched from the network, on an opt-in basemap when asked. Each can be
copied and saved to a file as its raw bytes. A large value is fetched only when the panel shows
it, so a table of photos scrolls as quickly as a table of names.

## The question

Four tasks come up, in this order of frequency:

1. **"What is in this blob?"** A picture, a document, compressed data, a serialized object, or
   garbage. The first bytes usually say, and the size does.
2. **"Show me the picture."** An avatar, a product photo, a scanned receipt, a thumbnail.
3. **"Where is this?"** A point, a route or an area, and whether it is where it should be: in
   the right town, the right way round (longitude and latitude swapped is the classic), closed,
   not empty.
4. **"Give me the file."** The bytes saved as they are, to open in another program or attach to
   a ticket.

## What other tools show

Read from their documentation on 2026-11-29; where a page doesn't say something, it is left out.

- **DataGrip** ([data editor](https://www.jetbrains.com/help/datagrip/data-editor.html),
  [viewing data](https://www.jetbrains.com/help/datagrip/tables-view-data.html),
  [data views settings](https://www.jetbrains.com/help/datagrip/settings-tools-database-data-views.html)):
  a value editor and a record view beside the grid, with tree and text modes. The user picks how
  a value is shown: a highlighting language, a display type for binary data (16-byte values as
  a UUID by default), **View Image** on a cell's menu. **Save LOB…** writes a value to a file
  and **Load File…** reads one into a cell. By default only the first 1024 bytes of a value are
  loaded, raised in the settings for bigger images. A **Geo viewer** draws a PostGIS table (SRID
  4326, WKT or WKB) or a CSV file's geometry on a map in an embedded browser; a row's click
  moves the map to it and a pin's click selects the row.
- **DBeaver** ([value panel](https://dbeaver.com/docs/dbeaver/Value-Panel/),
  [data editor settings](https://dbeaver.com/docs/dbeaver/Data-Editor-preferences/),
  [spatial data](https://dbeaver.com/docs/dbeaver/Working-with-Spatial-GIS-data/)): a value
  panel (F7) whose content viewer is picked from Binary, Text, JSON and XML, with an HTML
  preview and a map, and **Load from file**, **Save to file** and **Open in external editor**.
  Images are shown through an embedded browser when a setting is on. Settings cap how much of a
  large object is kept in memory and cache blobs up to a size. Any text or binary column can be
  shown as a geometry, with an SRID, inverted coordinates and MySQL's format as options; the map
  is Leaflet with tile layers to pick from or add, each column in its colour, a click on a shape
  showing its row, and settings for a default SRID and the most objects drawn. GIS support for
  some engines (SQL Server, Snowflake, BigQuery, Databricks and others) is in its paid editions.
- **DBX** ([data grid](https://dbxio.com/en/docs/data-grid), and its
  [source](https://github.com/t8y2/dbx) where the page is short): a cell details panel that
  chooses by itself. Bytes whose first bytes are PNG, JPEG, GIF, WebP, BMP, AVIF or SVG are shown
  as an image, as are `data:image` strings and image links, up to 8 MiB. Other bytes are a hex
  view of 16 bytes a row, an eight-digit offset and the bytes as text with `.` for the rest, with
  **Download value** as raw bytes or decoded text, and **Import from file** up to 16 MiB. A
  geometry's WKT or EWKT is drawn alone on a small canvas fitted to its bounds, with no basemap
  and no axes; **Layer preview** puts every geometry column of the result on one Leaflet map over
  OpenStreetMap, Esri or CARTO tiles or a tile URL of the user's own, with the SRID read from the
  column or assumed to be WGS 84. Long values are loaded in part, and loading the rest needs a
  primary key.

So the shape people know: a panel that picks the viewer from the value, a way to override it,
a hex view of offset, bytes and text, an image fitted to the panel, the raw bytes to and from a
file, a map that can show one value or a whole column, and a limit on how much of a value is
loaded until asked.

## What the user sees

### Choosing the viewer

The value panel's header already says the column's name. It gains a line under it that says
what the value is, and a **Show as** menu on the right:

```text
+--------------------------------------------------+
| Value of avatar                     Show as ▾  ⋯ |
| PNG image, 512 × 512, 48.2 KB                    |
+--------------------------------------------------+
|                                                  |
|                 (the picture)                    |
|                                                  |
+--------------------------------------------------+
| Fit  100%  −  +              Copy  Save…         |
+--------------------------------------------------+
```

- **The viewer is chosen by itself,** in this order: the column's declared type, then the
  value's first bytes or its text, then text (see [How a value is recognised](#how-a-value-is-recognised)).
- **Show as** lists every viewer that can read the value (Image, Hex, Map, Tree, Text), the
  chosen one ticked. A choice is kept for that column of that result, so the arrow keys move
  down a column of photos without switching back. Text is always there, and so is Hex for bytes.
- **The line under the name** says what was recognised and how big it is: *PNG image, 512 × 512,
  48.2 KB*; *PDF document, 1.3 MB*; *gzip data, 220 KB*; *16 bytes (a UUID:
  3f2a…)*; *Polygon, SRID 4326, 1 ring, 214 points*; *Bytes, 4.0 KB*.
- **The grid's cell** says the same in short when the value is too long to show whole, `<PNG
  image, 48.2 KB>` instead of `<blob, 49371 bytes>`, so a column of blobs can be read before any
  is opened.

### The hex view

```text
+--------------------------------------------------------------------------+
| Value of payload                                        Show as ▾  ⋯     |
| gzip data, 220.4 KB                                                       |
+--------------------------------------------------------------------------+
| 00000000  1F 8B 08 00 00 00 00 00  00 03 ED 5D 6B 73 DB 36  ...........]ks.6 |
| 00000010  12 FD 9E 5F 81 51 3F 5C  E7 62 49 94 25 DB 99 4E  ..._.Q?\.bI.%..N |
| 00000020  6F 26 4D 9B E6 E1 C4 99  A6 69 2E 37 33 C7 A1 48  o&M......i.73..H |
| …                                                                        |
+--------------------------------------------------------------------------+
| Offset 0x10, 8 bytes selected        Go to…   Copy ▾   Save…             |
+--------------------------------------------------------------------------+
```

- **The layout:** an offset of eight hexadecimal digits; 16 bytes a row in two groups of eight,
  upper-case; the same bytes as text, printable ASCII as itself and every other byte as `.`.
  When the panel is too narrow for 16, it shows 8 a row, so it never scrolls sideways.
- **Only the rows on screen are drawn,** however long the value: 64 MiB is four million rows,
  and drawing a screenful costs the same as for a 1 KB value.
- **Selecting:** drag across the bytes or the text, Shift-click to extend; the same bytes are
  highlighted on both sides, and the footer says where the selection starts and how long it is.
  **Go to…** jumps to an offset typed in hexadecimal or decimal.
- **Copy as** copies the selection, or the whole value with nothing selected: **as hex**
  (`1F 8B 08 00`), **as a literal** in the engine's own spelling (`'\x1f8b0800'` for
  PostgreSQL, `X'1F8B0800'` for SQLite, `0x1F8B0800` for MySQL, MariaDB and SQL Server), **as
  Base64**, or **as text** (UTF-8, with any invalid byte replaced). ⌘C stays the grid's,
  copying its selected cells.
- **Save…** writes the raw bytes of the whole value to a file, named after the column and the
  row's key where it has one (`avatar-42.png`), with the extension of what was recognised, or
  `.bin`.
- **Text, not hex:** **Show as › Text** decodes the bytes as UTF-8, and says how many bytes
  weren't valid.
- **A UUID:** a value of exactly 16 bytes has a line *As a UUID: 3f2a…*, with Copy, since many
  schemas store UUIDs in `BINARY(16)`.
- **Not editable byte by byte.** On a grid that can be edited, **Load from file…** sets the cell
  to a file's bytes (question 5), and the change is submitted with the grid's others.

### The image view

- **Fitted to the panel** by default, never enlarged past its own size; **100%** shows it pixel
  for pixel, and **−**, **+**, ⌘-scroll or a pinch zoom it, a drag moves it. A checkerboard
  shows behind transparent pixels.
- **The line under the name** says the format and the size in bytes, and the zoom bar the
  size in pixels. A GIF or an animated WebP shows its first frame. A JPEG's orientation is
  applied, so a phone's photo stands the right way up.
- **Formats drawn** (question 4): PNG, JPEG, GIF, WebP, BMP, ICO, and SVG, drawn with the
  SVG renderer DbRover already ships, without loading anything an SVG refers to outside itself.
  An SVG is drawn in a process of its own, `dbrover draw-svg`, started from the app's own
  program: how much stack and memory an SVG needs can't be told before drawing it, and nothing in
  Rust recovers from a thread that runs out of stack. The process has 20 seconds and, on Linux,
  2 GB. One that stops without a picture is shown as an SVG that can't be drawn. Raster formats
  are decoded in the app, whose decoders have limits.
  **Named but not drawn:** AVIF, HEIC, TIFF, PSD: the line says what it is, **Show as** offers Hex,
  and **Save…** gives the file.
- **Images in text:** a `data:image/png;base64,…` URL, or Base64 text whose decoded first bytes
  are an image, is shown as the image, with **Show as › Text** for the text. A link to an image
  (`https://…/a.png`) is not fetched; the panel shows it as text, as now.
- **Save…** writes the bytes as stored, never re-encoded. **Copy** copies the image to the
  clipboard where the system clipboard takes images, and **Copy as › As Base64** copies its
  bytes as text.

### The map

```text
+--------------------------------------------------+
| Value of location                   Show as ▾  ⋯ |
| Polygon, SRID 4326, 1 ring, 214 points           |
+--------------------------------------------------+
|  48.87 ┤        ╱‾‾‾‾‾╲                          |
|        │      ╱        ╲__                       |
|  48.86 ┤     │            ╲                      |
|        │      ╲___________╱                      |
|  48.85 ┼──────┬──────┬──────┬──────               |
|            2.33   2.34   2.35   2.36             |
+--------------------------------------------------+
| 2.3412, 48.8597          Fit  Map | WKT | GeoJSON |
+--------------------------------------------------+
```

- **Drawn on plain axes,** with egui's own painter: points as dots, lines as strokes, polygons
  filled lightly with their outline and their holes, a collection with each part in turn. The
  axes are labelled in the geometry's own units, longitude and latitude for a geographic SRID.
  Nothing is fetched from the network.
- **Moving around:** scroll or pinch to zoom about the pointer, drag to pan, double-click or
  **Fit** to see it all again. Hovering shows the coordinates under the pointer, and over a
  vertex, its own (with Z and M where it has them).
- **The text beside it:** **WKT** shows the geometry as Well-Known Text (EWKT, `SRID=4326;…`,
  where it has an SRID), and **GeoJSON** as GeoJSON, each with **Copy**. **Show as › Hex** shows
  the stored bytes, for a binary geometry.
- **The right way round:** a geographic shape with a latitude past ±90 is drawn and said
  (*latitude 2.35, longitude 48.85? The coordinates may be swapped*), the classic mistake.
- **An empty geometry** says *Empty polygon*; an invalid one (a ring not closed, too few
  points) is drawn as far as it reads and the problem is said.
- **A column on one map** (question 9): **Map of column** in the panel's `⋯` menu, or on the
  column header's menu, draws that column's geometry for every loaded row, the selected row's
  in the accent colour. Clicking a shape selects its row, and the arrow keys moving through the
  rows move the highlight. As **Filter loaded rows** does, it covers the rows loaded so far and
  says so.

### The basemap, when asked

Off by default (question 8). **Settings › Value panel › Map background** offers:

- **None** (the default): plain axes, as above.
- **OpenStreetMap:** OpenStreetMap's standard tiles, with *© OpenStreetMap contributors* in the
  corner, as their [tile usage policy](https://operations.osmfoundation.org/policies/tiles/) asks.
- **A tile server of your own:** a URL template with `{z}`, `{x}` and `{y}`, and its own
  attribution text.

The setting says, beside it, that tiles are fetched from that server for the area on screen, so
the server learns which part of the world is being looked at. With a basemap on:

- **Only geographic shapes are placed on it:** SRID 4326 (WGS 84), 3857 (Web Mercator), 4269 and
  4258 (treated as WGS 84, close enough at a basemap's scale), PostGIS `geography` and SQL
  Server `geography`, and GeoJSON, which is WGS 84 by definition. The view switches to Web
  Mercator to match the tiles. Any other SRID stays on plain axes, and the panel says why:
  *SRID 27700 isn't placed on the map; DbRover converts only between WGS 84 and Web Mercator.*
- **Tiles are kept** in DbRover's cache folder, up to 100 MB, oldest first out, and fetched with
  a User-Agent naming DbRover and its version, at most two at a time, only for what is on
  screen, never ahead.
- **Without a network,** the shapes are drawn as without a basemap and the tiles that didn't
  come are grey; nothing waits for them.

## How a value is recognised

### By the column's declared type

Each dialect maps its type names to what the column holds, as `Dialect::value_kind` already maps
them for exports. A new `Dialect::value_content(type_name) -> ValueContent`:

| `ValueContent` | PostgreSQL | MySQL, MariaDB | SQLite | DuckDB | SQL Server | ClickHouse |
| --- | --- | --- | --- | --- | --- | --- |
| `Bytes` | `bytea` | `BINARY`, `VARBINARY`, `TINYBLOB` … `LONGBLOB`, `BIT` | `BLOB` (and a value of storage class BLOB, whatever the column says) | `BLOB` | `binary`, `varbinary`, `image` | `FixedString`; `String` only by content |
| `Geometry` | `geometry`, `geography` (PostGIS, typmod's SRID) | `GEOMETRY`, `POINT`, `LINESTRING`, `POLYGON`, `MULTI…`, `GEOMETRYCOLLECTION` | GeoPackage's and SpatiaLite's `POINT`, `GEOMETRY`, … | `GEOMETRY` | `geometry`, `geography` | `Point`, `Ring`, `LineString`, `MultiLineString`, `Polygon`, `MultiPolygon` |
| `Json`, `Xml` | as today | as today | | | | |

The type travels with the column (`ColumnInfo::type_name`) and, new, with the cell into the
panel: `ViewedCell` gains the column's type and the row's key, which it doesn't have today.

**Where the type isn't known.** PostgreSQL's console runs over the simple query protocol, which
gives no column types (ADR 0004), so a console query's `bytea` and PostGIS columns come with
`type_name: None`. A table's data tab knows them from the catalog; a console query is
recognised by its content, below.

### By the value's content

Checked in order, on the bytes (decoded from the cell's text, below) or the text:

| Recognised as | How | Viewer |
| --- | --- | --- |
| PNG | `89 50 4E 47 0D 0A 1A 0A` | Image |
| JPEG | `FF D8 FF` | Image |
| GIF | `GIF87a`, `GIF89a` | Image |
| WebP | `RIFF` + 4 bytes + `WEBP` | Image |
| BMP | `BM`, and a header whose size fits | Image |
| ICO | `00 00 01 00` and a count from 1 to 255 | Image |
| SVG | text, after any XML declaration and comments, starting `<svg` | Image (and Text) |
| AVIF, HEIC | `ftyp` at offset 4 with brand `avif`, `heic`, `heix`, `mif1` | Hex, named |
| TIFF | `II*\0`, `MM\0*` | Hex, named |
| PDF | `%PDF-` | Hex, named |
| gzip, zstd, zip, bzip2, xz | `1F 8B`, `28 B5 2F FD`, `PK\x03\x04`, `BZh`, `FD 37 7A 58 5A 00` | Hex, named |
| Parquet, SQLite database | `PAR1`, `SQLite format 3\0` | Hex, named |
| EWKB or WKB geometry | a byte order of `00` or `01`, a known geometry type (with EWKB's flags or ISO's 1000s), and a body that reads to its exact end | Map |
| MySQL geometry | 4-byte SRID, then WKB reading to its end | Map |
| GeoPackage geometry | `GP`, a version, flags, the envelope the flags give, then WKB | Map |
| SpatiaLite geometry | `00`, a byte order, SRID, MBR, `7C`, a class, …, `FE` at the end | Map |
| SQL Server geometry | its serialization's header and lengths, reading to the end | Map |
| WKT, EWKT | text starting with a geometry keyword (or `SRID=n;`) that parses whole | Map (and Text) |
| GeoJSON | a JSON object whose `type` is a geometry type, `Feature` or `FeatureCollection`, with `coordinates` or `geometries` | Map (and Tree, Text) |
| Image in Base64 or a `data:` URL | `data:image/…;base64,`, or Base64 text of at least 16 characters that decodes to an image's first bytes | Image (and Text) |
| JSON, XML | as today | Tree, Text |
| Anything else | | Bytes: Hex; text: Text |

- **A geometry must read to its exact end.** A blob that happens to start with `01 01 00 00 00`
  is only taken as a point if it is exactly 21 bytes; this is what keeps a PostgreSQL console's
  hex text (`0101000020E6…`) from being mistaken, and what lets it be recognised without the
  type.
- **A text that is hex isn't taken for bytes,** except PostgreSQL's `\x…`, which is how the
  server writes `bytea` (its default `bytea_output = hex`), and only when the column's type
  isn't known to be text.
- **Sniffing reads at most the first 64 bytes,** or the whole value for a geometry, and runs off
  the UI thread for a value over 64 KB.

### The cell's text holds the bytes

Values stay text (ADR 0004), and W19 keeps that: a binary value's cell is its bytes written in
the engine's spelling, which the panel decodes back to bytes. Each driver writes its own
spelling today, each with its own copy of a 64-byte limit. W19b moves them into one place,
`dbrover-core::binary`, with the spellings as an enum and both directions tested:

| Spelling | Written by | Example |
| --- | --- | --- |
| `\x` and lower-case hex | PostgreSQL (the server's own), Redshift | `\x89504e47` |
| `0x` and hex | MySQL, MariaDB, SQL Server, Cassandra | `0x89504E47` |
| `x'…'` | SQLite | `x'89504e47'` |
| `\x` before each byte | DuckDB | `\x89PNG` |
| Base64 | BigQuery, MongoDB's and DynamoDB's binary in Extended JSON | `iVBORw==` |
| redis-cli quoting | Redis, Valkey | `"\x89PNG\r\n"` |

## Size limits and lazy loading

Two limits, both in **Settings › Grid** (question 2):

- **Kept in the grid: 64 KiB of each value** (written as 128 KiB of hex). A value up to that is
  in the cell whole, so the panel shows it at once, in any result, keyed or not: icons, avatars,
  thumbnails, short blobs, every geometry short of a country's border. A longer value's cell
  holds its first 64 bytes, for recognising it, and its length: `<PNG image, 2.3 MB>`. A page
  of 500 rows of large blobs then costs at most 64 MB, against the unbounded `bytea` of today.
- **Read for the panel: up to 64 MiB.** When the panel shows a value that wasn't kept whole, it
  fetches it, by the row's key, with one statement on the explorer's connection, so the
  console's unread rows and open transaction are left alone (a row the console's own
  transaction hasn't committed isn't seen there):

  ```sql
  SELECT substring("avatar" FROM 1 FOR 67108864), octet_length("avatar")
  FROM "public"."users" WHERE "id" = 42
  ```

  (`SUBSTR` and `LENGTH` on SQLite, `SUBSTRING` and `LENGTH` on MySQL, `SUBSTRING` and
  `DATALENGTH` on SQL Server; DuckDB 1.5's `substring` takes only text, so its part is cut
  from the value's hex, `unhex(substring(hex(…), 1, 2n))`.) The panel says *Reading 2.3 MB…*
  with **Cancel**, and the grid stays usable meanwhile; one fetch at a time, the next selection
  cancelling the last. A value past 64 MiB shows its first 64 MiB, says so, and **Save…** saves
  only what was read, saying that too.
- **Without a key** (a join, an aggregate, a view without one, a console query the grid can't
  tie to a table), a value longer than what was kept can't be fetched again: the panel shows
  what it has, says why the rest isn't there, and that **Settings › Grid** keeps more from the
  next run.
- **Nothing is fetched while the panel is shut,** and the grid never fetches a whole value to
  draw a cell.
- **The fetch is recorded nowhere** (question 12), as the explorer's reads aren't; it is in the
  log console with its statement.

**PostgreSQL's console** gets every `bytea` whole from the server, because the simple query
protocol has no limit to ask for. The driver keeps the first 64 KiB of the text and the length,
as the others do, so the grid's memory is bounded the same way; the server still sends it all,
which the manual says, with `substring()` as the way to send less.

**Decoding an image** happens off the UI thread, with limits on its size (16,384 pixels a side,
and 512 MiB to decode into), so a malformed or hostile file can't hold or crash the app; past
them, the panel says why and shows the hex view. The decoded texture is kept for the cell on
screen and the one before, and dropped after. An image with a longer side
than the graphics card's textures (often 8,192 or 16,384) is drawn reduced to it; **Copy** gives
the whole image. A map tile is 1,024 a side at most.

## Geometry

### The model

A new crate, `dbrover-geometry`, pure and without I/O:

- **`Geometry`**: `Point`, `LineString`, `Polygon` (rings), `MultiPoint`, `MultiLineString`,
  `MultiPolygon`, `GeometryCollection`, each possibly empty, with `Coord { x, y, z, m }` (Z and M
  optional) and an optional SRID, plus whether it came from a `geography`.
- **Readers**, each a pure function from bytes or text: WKB (OGC, ISO's Z and M codes,
  PostGIS's EWKB flags and SRID), MySQL's internal form (an SRID, then WKB), GeoPackage's
  binary header, SpatiaLite's blob, SQL Server's serialization, WKT and EWKT, GeoJSON, and
  ClickHouse's nested arrays with their declared type.
- **Writers** for WKT, EWKT and GeoJSON, for the panel's text and Copy.
- **Curves** (`CircularString`, `CompoundCurve`, `CurvePolygon`, `MultiCurve`, `MultiSurface`)
  are read and drawn as segments, 32 per arc, and said as curves; `Triangle`, `TIN` and
  `PolyhedralSurface` as polygons.
- **No GEOS, no PROJ:** nothing in W19 computes on geometries (no validity check beyond reading,
  no area, no union), and the only conversion is WGS 84 to and from Web Mercator, a formula.

- **Limits:** collections go 128 deep at most, as in the `wkt` crate, since the readers and the map
  call themselves for each level. A value with a position that is infinite, NaN or past 1e100
  isn't taken for a geometry: the map's triangulation panics on some of them.

Question 6 asks whether to write the readers or take georust crates (`wkb`, `wkt`, `geozero`).

### Which types reach the map, on each engine

| Engine | Types | What arrives today | In W19 |
| --- | --- | --- | --- |
| PostgreSQL + PostGIS | `geometry`, `geography` | hex EWKB as text, whole (tried on PostGIS 3.5: `SRID=4326;POINT(2.35 48.85)` is `0101000020E6100000CDCC…`) | read from the text; the SRID from the EWKB, or the typmod (`geometry(Point,4326)`) in a data tab |
| Redshift | `GEOMETRY`, `GEOGRAPHY` | hex EWKB, through the PostgreSQL driver | the same reader; nothing in C7's code changes |
| MySQL 8 | `GEOMETRY` and its subtypes | `0x…` up to 64 bytes, a placeholder past | the inline limit; the SRID from the value. Tried on 8.4: the stored form of `POINT(48.85 2.35)` in SRID 4326 is `E6100000` then WKB with **x = 2.35, y = 48.85**, longitude first, whereas `ST_AsBinary` gives latitude first, so the raw bytes are what DbRover reads |
| MariaDB | the same | the same | the same. Tried on 11.4: the stored form keeps the WKT's order, `POINT(48.85 2.35)` in 4326 stays x = 48.85, so the bytes are read as they are on both |
| SQLite + GeoPackage | GeoPackage geometry blobs in a `gpkg_geometry_columns` table | `x'…'` up to 64 bytes | read by the `GP` header; the SRID from it |
| SQLite + SpatiaLite | SpatiaLite blobs | the same | read by its markers, without `mod_spatialite` loaded |
| DuckDB 1.5 | `GEOMETRY`, built in since 1.5 and stored as WKB | tried with the bundled 1.5: a blob of WKB, its column typed `blob` | WKB, recognised by content |
| SQL Server | `geometry`, `geography` (CLR types) | `0x…` up to 64 bytes; `type_name: None` | the inline limit, its serialization read (`geography` stores latitude first). tiberius 0.13 keeps a column's `UdtInfo` to itself, so a console's value is read as a `geometry`; a table's data tab knows which from the catalog |
| ClickHouse | `Point`, `Ring`, `LineString`, `MultiLineString`, `Polygon`, `MultiPolygon` | JSON arrays, typed (tried on 25.8: `(1.5,2.5)` is a `Point`, `[[(0,0),(1,0),(1,1),(0,0)]]` a `Polygon`) | read by the declared type |
| Any engine | WKT, EWKT, GeoJSON in text or JSON | text | recognised by content |
| Snowflake | `GEOGRAPHY`, `GEOMETRY` | GeoJSON, its default output format (*to check*) | GeoJSON |
| BigQuery | `GEOGRAPHY` | WKT (*to check*) | WKT |
| Trino, Athena, Databricks | `Geometry`, `GEOMETRY`, `GEOGRAPHY` | text the engine writes (*to check* each) | WKT or WKB, by content |
| MongoDB, Elasticsearch, OpenSearch | GeoJSON in a document, `geo_point`, `geo_shape` | Extended JSON, JSON | GeoJSON from the tree's object: **Show on map** on a JSON tree line that holds one |

**The SRID** comes from the value (EWKB, MySQL, GeoPackage, SpatiaLite, SQL Server), the
declared type (PostGIS's typmod), the format (GeoJSON is WGS 84), or nowhere (WKT, plain WKB):
then the shape is drawn on plain axes, and **Show as › Map › Coordinates are longitude and
latitude** treats it as WGS 84 for that column.

### Drawing

- **Fitted** to the shape's bounds with a margin, the same scale on both axes. For a geographic
  SRID on plain axes, the horizontal scale is the vertical one times the cosine of the middle
  latitude, so Paris isn't drawn twice as wide as it is.
- **Axes** with ticks at round numbers (1, 2 or 5 times a power of ten) and light grid lines,
  in the theme's colours, as W12's charts draw theirs.
- **Polygons are filled** by triangulating their rings with their holes (question 7 names the
  triangulation), and outlined; a ring that won't triangulate is outlined only.
- **Simplified for the screen:** each line drops the vertices that fall within half a pixel of
  the last one kept, so a coastline of a million points draws as fast as a square, and
  zooming in brings the detail back. As built (W19f), the simplification runs each frame on
  the UI thread, which a value of a few hundred thousand points keeps smooth, and a polygon's
  triangles are worked out once, in its own coordinates; moving them off the UI thread waits for
  a value that needs it.
- **Caps:** one value of up to 5 million vertices; **Map of column** up to 10,000 shapes and
  5 million vertices in all, past which it draws the first ones and says so.

## Copy, save and load

| Action | Where | What it does |
| --- | --- | --- |
| **Copy** | every viewer | the value as stored, as today for text; for bytes, as hex; for an image, the image |
| **Copy as** | hex view | as hex, as the engine's literal, as Base64, as text |
| **Copy as** | map | as WKT, EWKT, GeoJSON, and the stored hex |
| **Save…** | every viewer of bytes | the raw bytes, whole, to a file, with the recognised extension; for a geometry from text, the text |
| **Load from file…** | the hex and image views, on a grid that can be edited | sets the cell to the file's bytes, up to 16 MiB, submitted as a literal with the grid's other changes (question 5) |
| **Copy value** | the grid's cell menu | unchanged: the cell's text |

**Save…** uses the save dialog DbRover already has, starting in the last folder used. A value
not read whole (past the panel's limit, or without a key) says so in the dialog and saves what
was read only if confirmed.

## Safety

- **Viewing writes nothing,** and is allowed on read-only data sources; the fetch by key is a
  `SELECT`, run through the read-only guard (W11) like any other.
- **Load from file** is an edit like typing in a cell: refused on a read-only data source,
  asked about on a careful one when the grid's changes are submitted, recorded in History as a
  grid edit with each literal past 1,024 characters cut, saying its length
  (`'\x89504e47…' (96.4 KB)`), never the whole file; the log shows it cut the same way. Bytes
  set in a binary column are written as the dialect's binary literal (`X'89504E47'` on
  SQLite), which also writes back a blob edited by hand in the engine's spelling.
- **Nothing in a value runs:** an SVG's scripts and external references are ignored by the
  renderer, an image's metadata is read only for its orientation, and no link in a value is
  fetched.
- **The basemap** is the only network use, off by default, and sends only tile coordinates.

## History and MCP

- **History** (question 12): nothing new. Viewing isn't a statement of the user's; the fetch by
  key is in the log console, as the explorer's reads are. **Load from file** is recorded as any
  grid edit.
- **MCP** (question 11): no new tool. An assistant's `query` gets cells as text, which for
  bytes now holds up to the inline limit in the engine's spelling, and says the length past it.
  Sending images to an assistant as image content is worth asking about separately.

## How it's built

- **`dbrover-core`:** `binary` (the spellings, writing with the inline limit and the
  placeholder, reading back, tested both ways); `content` (recognising a value's kind from its
  first bytes or text: `ValueContent`, `ImageFormat`, the named formats, pure and table-tested);
  `Connection::read_value(&ValueAddress, max_bytes)` with a default `Unsupported`, where a
  `ValueAddress` is a table, a column and the row's key.
- **`dbrover-sql`:** `Dialect::value_content`; the statement `read_value` runs per dialect, with
  its length function, golden tested.
- **The drivers** (SQLite, MySQL for both flavours, DuckDB, SQL Server, Cassandra, PostgreSQL's
  `bytea` text): the shared writer instead of each one's own 64-byte rule; `read_value`; SQL
  Server's UDT type names.
- **`dbrover-geometry`** (new): the model, readers, writers and simplification, pure.
- **`dbrover-engine`:** `Command::ReadValue`, answered on the explorer's connection and
  cancellable; the tile fetcher, behind a `TileSource` trait, through the `ureq` client the
  engine already has, with its disk cache.
- **`dbrover-app`:** `ViewedCell` with the column's type and the row's key; the viewers as one
  `Viewer` per kind (`TextViewer`, `TreeViewer`, `HexViewer`, `ImageViewer`, `MapViewer`)
  behind the panel, so **Show as** is a list of those that accept the value and nothing branches
  on the kind twice; the column map; **Settings › Grid** and **Settings › Value panel**.
- **Dependencies:** `image`'s `jpeg`, `gif`, `webp`, `bmp` and `ico` features beside its `png`
  (pure Rust decoders; `zune-jpeg` is already in the lock file); question 6's geometry readers;
  question 7's triangulation. Nothing in C.

## Testing without new services

- **Pure tests, on every runner:** each content signature, and near misses (a BMP header with a
  wrong size, 20 bytes that start like a point); each binary spelling written and read back;
  every geometry reader against vectors **made by the servers** (PostGIS 3.5, MySQL 8.4 and
  ClickHouse 25.8 gave the ones above on 2026-11-29; SQL Server's and MariaDB's are made the same
  way in their layer), each format's truncated and corrupted forms refused without a panic, and
  WKB written and read back for every type with Z and M. Images are made by the tests with
  `image`'s encoders, so no binary fixture is checked in beyond a few small SVG, ICO and AVIF
  headers.
- **Driver tests, on the compose servers CI already starts:** a `bytea` of 1 MB through
  PostgreSQL's console and data tab; `BLOB`, `VARBINARY` and `GEOMETRY` on MySQL and MariaDB
  (written, listed, read by key past the inline limit); `varbinary`, `geometry` and `geography`
  on SQL Server; ClickHouse's geo types. SQLite and DuckDB in process on every runner,
  GeoPackage and SpatiaLite blobs written by the test from recorded bytes, DuckDB's `GEOMETRY`
  where the bundled build has it without a download (*to check*).
- **PostGIS:** the compose `postgres:17` has no PostGIS, and the `postgis/postgis` images have no
  arm64 build (tried on 2026-11-29: it needed `--platform linux/amd64` and ran under emulation
  on an Apple-silicon Mac). So PostGIS is tested by the hex EWKB it writes, recorded from 3.5,
  which is exactly the text the driver passes through, plus one test that runs only when
  `DBROVER_TEST_POSTGIS_URL` is set, for a local check (question 10). Switching the compose
  image instead would make every PostgreSQL test run under emulation on a Mac.
- **The app, with kittest:** the viewer chosen for each kind of cell; **Show as** kept down a
  column; the hex view's rows, selection and each Copy; **Save…** writing the exact bytes; a
  large value fetched by key with *Loading…* and Cancel, and one without a key saying why;
  Load from file refused on a read-only data source; the map's fit, zoom and hover
  coordinates; **Map of column** selecting a row; with the basemap off, a fake `TileSource`
  that fails the test if asked for anything.
- **Pictures:** new scenes on the SQLite shop fixture, which gains a `products.photo` column (an
  image the scene makes) and a `stores` table with GeoPackage locations: `value-image`,
  `value-hex`, `value-map`, `value-map-column`. The basemap is pictured with a fake tile source
  of plain squares, so the scene needs no network.

No job and no service is added.

## Options weighed

### Bytes as text, or a typed bytes cell

Bytes could travel as bytes, beside the text cells, which would halve their memory and drop the
decoding. It would reopen ADR 0004 for every driver, the exports, MCP and the history, for a
saving the inline limit already bounds. Keeping text, with one shared spelling module and a
limit, changes four drivers' copies of the same rule into one, and the panel decodes what it
shows.

### Everything kept in the grid, or nothing

Keeping whole values makes the panel instant and every result viewable, and lets a page of
photos take gigabytes. Keeping only a preview and fetching every value by key keeps memory flat
and leaves every keyless result without a viewer. A limit on what is kept, with a fetch by key
past it, makes the common cases (small images, geometries) instant everywhere and the large
ones possible where a key exists.

### Plain axes, or a map

A basemap is what people picture, and it needs a tile server, a network, a provider's terms, and
sends the area looked at to a third party. Most questions about a value (is it the right shape,
the right way round, roughly here) are answered on axes with coordinates. Axes by default, with
a basemap one setting away, keeps DbRover working offline and private by default.

### Reprojection with PROJ, or only Web Mercator

PROJ would place every SRID on a basemap, and brings a C library, its database of
transformations and a network grid download of its own. WGS 84 and Web Mercator cover nearly
every web application's data; other SRIDs are drawn on their own axes, which is exact.

## Layers

1. **W19a — The plan:** this design, and the roadmap's entry.
2. **W19b — Bytes in the grid:** `dbrover-core::binary` (spellings, the inline limit, the
   placeholder with the recognised kind) and `content` (signatures); `Dialect::value_content`;
   the drivers moved onto them (SQLite, MySQL and MariaDB, DuckDB, SQL Server, Cassandra,
   PostgreSQL's `bytea` text); `ViewedCell` with the column's type, and the panel's line
   saying what a value is; **Settings › Grid › Keep in each cell up to**. Tests: every spelling both ways, every signature, each
   driver's cell for a short and a long blob on the compose servers.
3. **W19c — The hex view and whole values:** `ViewedCell` with the row's key, the statement
   that reads part of a value by its key per dialect (`RowSql::read_value`),
   `Command::ReadValue` with Cancel; the hex view, its selection, **Go to…**, **Copy as**,
   **Save…**, the UUID line, **Show as** with Text and Hex; **Settings › Grid › Read for the
   value panel up to**. Kittest tests, and the read on each compose server past the inline
   limit.
4. **W19d — The image view, and loading a file:** `image`'s decoders, SVG through the renderer
   already shipped, the limits, decoding off the UI thread, fit and zoom, orientation, Base64
   and `data:` images, Copy and Save; **Load from file…** in the hex and image views (moved
   from W19c, whose pull request was large enough). Tests with images the tests make, and a
   hostile header refused.
5. **W19e — Reading geometries:** `dbrover-geometry`'s model, readers and writers, with server-
   made vectors; the drivers' geometry columns (MySQL's and MariaDB's, SQL Server's UDT names
   and bytes, ClickHouse's types, DuckDB's `GEOMETRY`, SQLite's GeoPackage and SpatiaLite
   blobs); recognising geometries by content. The panel shows a geometry's WKT, EWKT and GeoJSON
   as text, before any drawing.
6. **W19f — The map on plain axes:** the `MapViewer` (fit, axes, zoom, pan, hover, holes,
   simplification, the swapped-coordinates hint), **Map of column**, **Show on map** in the JSON
   tree. Kittest tests on the SQLite fixture and MySQL.
7. **W19g — The basemap, opt-in:** **Settings › Value panel › Map background**, Web Mercator,
   the `TileSource` with its cache, attribution and User-Agent, the offline fallback. Tests with
   a fake tile source, and that none is asked for while it is off.
8. **W19h — Manual and demo note:** the value panel's section of
   [Query consoles](../book/src/consoles.md) and [Table data](../book/src/table-data.md)
   extended, with pictures from the new scenes; the settings in
   [Settings](../book/src/settings.md); the roadmap's demo note; the exit as a test, `w19_exit`.

Each layer compiles and passes on its own, with tests in the test binaries CI already runs. The
order puts images and hex first, which most blob columns need, and geometry last, the largest.

**Exit:** on the SQLite shop fixture, selecting a product's `photo` shows the picture with its
format and size, **Save…** writes the same bytes, and **Show as › Hex** shows them with offsets;
a 5 MB blob in a keyed table is fetched when shown and not before, and one in a join says why it
can't be; on the MySQL test server, a `POLYGON` in SRID 4326 is drawn on axes labelled in
longitude and latitude, its WKT and GeoJSON copy, and **Map of column** selects a row when its
shape is clicked; PostgreSQL's `bytea` and a recorded PostGIS value are shown the same way; with
the basemap off, no request leaves the app.

## Decisions

The twelve open questions below were answered on 2026-11-30, all as proposed; the rest are
confirmed as their layers are built.

| Question | Proposed | Consequence |
| --- | --- | --- |
| Engines | **PostgreSQL (+PostGIS), MySQL, MariaDB, SQLite (+GeoPackage, SpatiaLite), DuckDB, SQL Server, ClickHouse**; text forms on every engine; the cloud engines' spellings golden tested | The servers CI starts and the engines in process; the rest recognised by what they write. |
| Bytes in the grid | **64 KiB kept per value, the rest fetched by key up to 64 MiB** | Small values instant everywhere; large ones where a key exists; memory bounded. |
| Choosing the viewer | **Declared type, then content, then text; Show as kept per column of a result** | No clicks for the common cases, one for the rest. |
| Images | **PNG, JPEG, GIF, WebP, BMP, ICO, SVG drawn; AVIF, HEIC, TIFF named** | Pure Rust decoders only. |
| Hex view | **Offset, 16 bytes, text; copy four ways; Save; Load from file up to 16 MiB** | Bytes in and out of the database without a script. |
| Geometry readers | **DbRover's own for the binary forms, georust's `wkt` for WKT, `serde_json` for GeoJSON** | Every engine's quirk under one test suite. |
| Drawing | **egui's painter, triangulated fills, simplified per pixel** | No web view, no map library. |
| Basemap | **Off; OpenStreetMap or a tile URL of your own, WGS 84 and Web Mercator only** | Offline and private by default. |
| A column on one map | **Yes, the loaded rows, up to 10,000 shapes** | "Where are all of these" in one look. |
| PostGIS in CI | **Recorded EWKB, and a local test behind `DBROVER_TEST_POSTGIS_URL`** | No image change, no emulation on a Mac. |
| MCP | **Nothing new** | Bytes reach an assistant as text, as today. |
| History | **Nothing new; the fetch by key in the log only** | Viewing leaves no trace in History. |

## Risks

- **A value taken for what it isn't.** A blob that starts like a GIF, a text that parses as WKT
  by accident (`POINT(1 2)` in a comment column). Geometries must read to their exact end,
  images must decode, and **Show as** is always there; a failed decode falls back to hex and
  says why.
- **A hostile or huge image.** The decode limits, off the UI thread, and the fallback to hex.
- **Memory.** The inline limit bounds the grid; the panel's limit bounds a fetch; textures are
  dropped once off screen. PostgreSQL's server still sends a whole `bytea` to the console, which
  the manual says.
- **Swapped coordinates and axis order.** MySQL's stored form is longitude first while its
  `ST_AsBinary` is latitude first, and SQL Server's `geography` stores latitude first. Each reader
  is tested on values made by its server, and the panel names a latitude past ±90.
- **SQL Server's serialization** is documented by Microsoft, not standard; its reader is tested
  against the compose server for every type, and a value it can't read falls back to hex.
- **Tile servers' terms.** OpenStreetMap's tiles are for light use with attribution and a real
  User-Agent; the cache, the two-at-a-time limit and no prefetching keep to that, and a tile URL
  of one's own is the answer for heavy use.
- **DuckDB's `GEOMETRY`,** new in 1.5, may reach the driver as an Arrow extension type; W19e
  checks what the bundled build gives and reads that.

## What stays out

- **Editing a geometry** on the map, or bytes in the hex view.
- **Rasters** (PostGIS `raster`, GeoTIFF): named, not drawn.
- **Fetching images from links** in a value.
- **Video, audio and documents** (PDF, Office): named and saved, not previewed.
- **Spatial queries from the map** (draw a box, get the rows inside it).
- **Reprojection** beyond WGS 84 and Web Mercator.
- **A map of a whole table** beyond the loaded rows: **Map of column** shows what is loaded,
  and **Load more rows** or a filter in the database brings in more.

## Open questions

Answered on 2026-11-30: all twelve as proposed. Kept as they were asked.

1. **Engines.** PostgreSQL with PostGIS, MySQL, MariaDB, SQLite with GeoPackage and SpatiaLite
   blobs, DuckDB, SQL Server and ClickHouse in W19, tested on the compose servers and in
   process; WKT, GeoJSON and Base64 images recognised in text on every engine; Snowflake,
   BigQuery, Trino, Athena, Databricks, Cassandra, MongoDB, DynamoDB and Redis by their
   spellings, golden tested from their documentation only? Or only the compose engines now?
2. **Bytes in the grid.** Keep up to **64 KiB** of each binary value in the cell, as the engine's
   hex, and fetch a longer one by the row's key when the panel shows it, up to **64 MiB**, both
   in **Settings › Grid**? Or keep only a 64-byte preview and always fetch by key (leaving keyless
   results without a viewer), or change ADR 0004 to carry bytes as bytes?
3. **Choosing the viewer.** Automatically, from the declared type, then the content, then text,
   with **Show as** to override, kept for that column of that result? Or keep a choice per table
   column across sessions?
4. **Image formats.** Draw PNG, JPEG, GIF (first frame), WebP, BMP, ICO and SVG, all with pure Rust
   decoders, and name AVIF, HEIC and TIFF without drawing them (AVIF needs a C decoder)?
   Recognise `data:` URLs and Base64 images in text, and never fetch image links?
5. **The hex view and files.** The layout above (offset, 16 bytes in two groups, text), Copy as
   hex, literal, Base64 or text, and **Save…**; and **Load from file…** into a grid that can be
   edited, up to 16 MiB, submitted as a literal with the grid's other changes, in W19? Or leave
   loading files for later?
6. **Geometry readers.** Write DbRover's own readers for the binary forms (WKB, EWKB, MySQL,
   GeoPackage, SpatiaLite, SQL Server), which are small and share one body, and take georust's
   `wkt` crate for WKT and `serde_json` for GeoJSON? Or take georust's `geozero` for every form
   it covers (all but SQL Server's and ClickHouse's)?
7. **Drawing.** egui's painter on plain axes, the horizontal scale corrected by latitude for
   geographic SRIDs, polygons triangulated with the `earcutr` crate (pure Rust, a port of
   Mapbox's earcut), simplified to the pixel, capped at 5 million vertices?
8. **Basemap.** Off by default; when turned on, OpenStreetMap's standard tiles with attribution or
   a tile URL of one's own; only WGS 84 and Web Mercator shapes placed on it; tiles cached up to
   100 MB. Or offer no basemap at all in W19?
9. **A column on one map.** **Map of column** in W19, for the loaded rows, up to 10,000 shapes,
   a click selecting the row? Or one value at a time only?
10. **PostGIS in CI.** Test PostGIS through the hex EWKB recorded from a real server, plus a local
    test behind `DBROVER_TEST_POSTGIS_URL`, keeping the compose `postgres:17`? Or switch the
    compose image to `postgis/postgis:17-3.5`, which runs under emulation on Apple-silicon Macs?
11. **MCP.** Nothing new: an assistant's `query` gets binary cells as text up to the inline
    limit? Or send recognised images to MCP clients as image content?
12. **History.** Nothing new: viewing isn't recorded, the fetch by key goes to the log console,
    and **Load from file** is recorded as a grid edit with its literal shortened?
