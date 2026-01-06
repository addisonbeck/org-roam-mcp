# org-roam-mcp

Model Context Protocol (MCP) server for org-roam memory operations.

## Overview

This MCP server provides standalone tools for reading and creating org-roam nodes, enabling integration with Claude Code and other MCP clients without requiring Emacs runtime.

## Features

- **Filesystem-based search**: No SQLite database dependency
- **Required Reading traversal**: Automatic context injection from referenced nodes
- **Jira integration**: Fetch ticket content via Atlassian MCP server
- **File link resolution**: Follow file references in Required Reading sections

## Development

### Prerequisites

- Nix with flakes enabled
- Org-roam directory at `~/Library/Mobile Documents/com~apple~CloudDocs/notes/roam/`

### Quick Start

```bash
# Enter development environment
nix develop

# Build the server
cargo build

# Run the server
cargo run

# Run tests
cargo test

# Lint
cargo clippy -- -D warnings
```

### Environment Variables

- `ORG_ROAM_DIR`: Path to org-roam notes directory (set automatically by Nix flake)
- `RUST_BACKTRACE`: Enable backtraces for debugging
- `RUST_LOG`: Control logging level

## Integration with gptel

Add to `mcp-hub-servers` in your gptel configuration:

```elisp
(setq mcp-hub-servers
      `(
        ;; ... other servers ...
        ("org-roam" . (:command "/path/to/org-roam-mcp"))
        ))
```

## Tools

### `ping`
Test tool that responds with "pong: {message}".

**Parameters:**
- `message` (string): Message to echo back

## License

MIT
