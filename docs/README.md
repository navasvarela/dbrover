# Documentation

Index of DbRover's contributor guides, architecture notes, feature designs, architecture decision records, and reviews.

## Start here

- [Architecture](architecture.md) — Crates, threading model, data flow, and core types
- [Testing](testing.md) — Driver conformance suite, UI testing strategy, screenshots, and manual build
- [Adding a database](adding-a-database.md) — Step-by-step guide to contributing support for a new database engine
- [Releasing](releasing.md) — Packaging, code signing, and the release workflow
- [DuckDB's prebuilt libraries](duckdb-prebuilt.md) — Linking DuckDB's prebuilt library locally and in CI
- [Persistence](persistence.md) — Config files, secrets, query history, and layout state
- [Settings folders](settings-folders.md) — Layout and migration of `~/.config/dbrover` and `~/.local/share/dbrover`

## Product and roadmap

- [Vision](vision.md) — Goals, non-goals, terminology, and what "personalised" means
- [Roadmap](roadmap.md) — Milestones and feature tracks with exit criteria
- [Brand](brand.md) — The logo, its files, and the colour palette
- [DbRover and other database tools](comparison.md) — Feature comparison against other desktop database clients
- [Measurements: start-up and size](measurements.md) — Start-up time and binary size benchmarks

## Design notes by feature

- [A cookbook of worked examples](cookbook.md) — Worked examples across SQL, NoSQL, and cloud engines
- [More databases](databases.md) — Roadmap for additional SQL engines and what each needs
- [NoSQL databases](nosql.md) — Design of Redis, MongoDB, Elasticsearch, and Cassandra
- [Cloud and big data](cloud-data.md) — Design of DynamoDB, Athena, BigQuery, and Trino
- [A well-rounded app](well-rounded.md) — Portable configuration, safety levels, SSH, audit history, and grid polish

- [`features/`](features/) — Core v1 feature specifications:
  - [Connection explorer](features/connection-explorer.md) — Data sources, catalog tree, and introspection
  - [SQL runner](features/sql-runner.md) — Editor, execution, result grid, and cancellation
  - [Log console](features/log-console.md) — Logging pipeline and what gets logged
  - [Keymap](features/keymap.md) — `keymap.toml` action IDs and key rebinding
  - [Look and feel](features/look-and-feel.md) — Themes, panels, fonts, icons, and data source colours
- [Buttons and menus](buttons-and-menus.md) — Toolbar, menu bar, and button hierarchy conventions
- [Charts as code](charts-as-code.md) — Declarative chart specifications for query results
- [Data search](data-search.md) — Searching across a database's data
- [Generating DDL with options](ddl-generation.md) — Configurable DDL generation across engines
- [ER diagrams](diagrams.md) — Entity-relationship diagram layout and interaction
- [Dialogs and tabs](dialogs-and-tabs.md) — Tabbed workspace and modal dialog conventions
- [Dump and restore](dump-restore.md) — Database dump and restore workflows
- [Editor ergonomics](editor-ergonomics.md) — SQL editor completion, formatting, and parameter prompts
- [Creating and changing database objects](entity-helpers.md) — Schema object dialogs that preview SQL before running
- [Data sources into projects](explorer-projects.md) — Grouping data sources into projects in the explorer
- [Exports and your own formats](exports.md) — Exporting result sets and custom export formats
- [Power in the grid](grid-power.md) — Result grid editing, filtering, sorting, and foreign-key navigation
- [Hackability](hackability.md) — Custom actions, snippets, themes, and WebAssembly plugins
- [History as an audit trail](history-audit.md) — Searchable query history and audit metadata
- [A native look on macOS](macos-look.md) — macOS menu bar, typography, and accent colour integration
- [MCP server](mcp-server.md) — Built-in MCP server and project-level permissions
- [Renderers: drawing without OpenGL 2](renderers.md) — Graphics backend choices and fallback renderers
- [The report's page and its editor](report-editor.md) — Report page layout and interactive editor
- [Reports](reporting.md) — Report definitions and rendering
- [Reports at scale](reports-at-scale.md) — Reports whose sources are too big for one machine's guardrails
- [Comparing schemas](schema-compare.md) — Schema diffing and comparison views
- [Server activity](server-activity.md) — Live server sessions, processes, and activity monitoring
- [Users beyond PostgreSQL](users-beyond-postgres.md) — User and role management across engines
- [Images, bytes and shapes in the value panel](value-viewers.md) — Rich viewers in the value inspector panel
- [Version control](version-control.md) — Git integration for saved consoles and project files

## Decisions

- [`adr/`](adr/) — Architecture decision records ([index](adr/README.md)):
  - [0001. UI toolkit: egui with egui_dock](adr/0001-ui-toolkit-egui.md)
  - [0002. Native drivers behind a trait, not sqlx](adr/0002-native-drivers-behind-a-trait.md)
  - [0003. UI and engine communicate only by messages](adr/0003-ui-engine-message-passing.md)
  - [0004. Query results as text](adr/0004-results-as-text.md)
  - [0005. Customisation through files and commands now, WebAssembly plugins later](adr/0005-customisation-files-commands-then-wasm.md)
  - [0006. Documents as Extended JSON text](adr/0006-documents-as-extended-json-text.md)
  - [0007. Arrow batches on bulk paths](adr/0007-arrow-on-bulk-paths.md)
  - [0008. A locked workspace reads a named bucket prefix](adr/0008-a-locked-workspace-reads-a-named-bucket.md)

## Reviews

- [Design review, December 2026](design-review-2026-12.md) — UI and interaction design review notes
- [Documentation review, December 2026](docs-review-2026-12.md) — Documentation audit and follow-up list
