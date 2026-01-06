use anyhow::Result;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters, ServerHandler},
    model::{CallToolResult, Content, Implementation, ProtocolVersion, ServerCapabilities, ServerInfo},
    service::ServiceExt,
    tool, tool_handler, tool_router,
    transport::stdio,
    ErrorData as McpError,
};
use schemars::JsonSchema;
use serde::Deserialize;

mod org_roam;

#[derive(Debug, Deserialize, JsonSchema)]
struct PingParams {
    message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ReadNodeParams {
    id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct CreateMemoryParams {
    title: String,
    #[serde(rename = "memory_type")]
    memory_type: String,
    tags: Vec<String>,
    aliases: Vec<String>,
    content: String,
}

#[derive(Clone)]
pub struct OrgRoamServer {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl OrgRoamServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    /// Ping tool that responds with "pong: {message}"
    #[tool(description = "Test tool that responds with pong")]
    async fn ping(&self, params: Parameters<PingParams>) -> Result<CallToolResult, McpError> {
        let response = format!("pong: {}", params.0.message);
        Ok(CallToolResult::success(vec![Content::text(response)]))
    }

    /// Read org-roam memory node by ID with Required Reading traversal
    #[tool(description = "Fetch full content of an org-roam node by its Roam ID. Includes the content of the requested memory, and any other files in that memory's '*Required Reading' section.")]
    async fn read_memory_node_by_id(
        &self,
        params: Parameters<ReadNodeParams>,
    ) -> Result<CallToolResult, McpError> {
        match org_roam::read_memory_node_by_id(&params.0.id).await {
            Ok(response) => {
                let json = serde_json::to_string_pretty(&response)
                    .map_err(|e| McpError::internal_error(format!("JSON serialization failed: {}", e), None))?;
                Ok(CallToolResult::success(vec![Content::text(json)]))
            }
            Err(e) => {
                let error_msg = format!("Failed to read memory node: {}", e);
                Err(McpError::internal_error(error_msg, None))
            }
        }
    }

    /// Create a new org-roam memory node
    #[tool(description = "Create a new org-roam memory node with validated metadata. Memory content should be richly backlinked in org-roam format: [[id:UUID][Description]]. Returns node ID, file path, and title.")]
    async fn create_memory(
        &self,
        params: Parameters<CreateMemoryParams>,
    ) -> Result<CallToolResult, McpError> {
        // Parse memory type from string
        let memory_type: org_roam::MemoryType = serde_json::from_str(&format!("\"{}\"", params.0.memory_type))
            .map_err(|e| McpError::invalid_params(format!("Invalid memory type: {}. Must be one of: episodic, semantic, procedural, associative, working, reflective, reference", e), None))?;
        
        match org_roam::create_memory(
            params.0.title,
            memory_type,
            params.0.tags,
            params.0.aliases,
            params.0.content,
        ).await {
            Ok(response) => {
                let json = serde_json::to_string_pretty(&response)
                    .map_err(|e| McpError::internal_error(format!("JSON serialization failed: {}", e), None))?;
                Ok(CallToolResult::success(vec![Content::text(json)]))
            }
            Err(e) => {
                let error_msg = format!("Failed to create memory node: {}", e);
                Err(McpError::invalid_params(error_msg, None))
            }
        }
    }
}

#[tool_handler]
impl ServerHandler for OrgRoamServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder()
                .enable_tools()
                .build(),
            server_info: Implementation {
                name: "org-roam-mcp".to_string(),
                version: "0.1.0".to_string(),
                ..Default::default()
            },
            instructions: Some("Org-roam MCP server providing tools for managing org-roam notes".to_string()),
            ..Default::default()
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let server = OrgRoamServer::new();
    server.serve(stdio()).await?.waiting().await?;
    Ok(())
}
