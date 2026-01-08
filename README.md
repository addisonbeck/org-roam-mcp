# org-roam-mcp

Model Context Protocol (MCP) server for org-roam memory operations.

## What it does

This MCP server provides programmatic access to your org-roam notes through three tools:

- **`read_memory_node_by_id`** - Fetch a node by its UUID, including content from all referenced nodes in the "Required Reading" section
- **`create_memory`** - Create new org-roam nodes with validated metadata and proper org-mode structure
- **`ping`** - Test connectivity

The server searches org files directly (no SQLite dependency) and handles org-roam ID links, file links, and Jira ticket references through MCP-to-MCP integration.

## License

MIT
