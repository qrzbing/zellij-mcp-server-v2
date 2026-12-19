# Changelog

All notable changes to this project will be documented in this file.

The format is based on Keep a Changelog 2.0.0.

## [Unreleased]

### Added

- Add a Nix flake for building, running, and installing `zms` with Zellij.

### Changed

- Update `zellij-utils` to 0.46.1 for Zellij 0.46.1 compatibility.

### Fixed

- Resolve sessions by their display name when Zellij names sockets by session id.
- Keep using the original socket path after renaming a session.
- Register new sessions under a session id and wait for initialization before returning.

## [1.0.2] - 2026-07-15

### Added

- Add global `-v` and `--verbose` flags for selecting the tracing log level.
- Add streamable HTTP MCP server transport.
- Show the current Zellij session in the interactive REPL prompt.

## [1.0.1] - 2026-07-09

### Added

- Add stdio MCP server framework.
- Add MCP tools for sessions, tabs, panes, and terminal IO.
- Add mdBook documentation site.
- Add interactive status command.
- Add interactive new-session, show-layout, and exit commands.
- Add interactive write and send-key commands.
- Add interactive command support for dumping selected screen lines.
- Add interactive pane list, attach, and detach commands.
- Add interactive pane rename and close commands.
- Add pane-targeted screen dumps after attaching a pane.
- Split pane listing into session and current-tab commands.
