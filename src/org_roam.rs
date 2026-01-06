use anyhow::{Context, Result};
use grep_regex::RegexMatcher;
use grep_searcher::{sinks::UTF8, SearcherBuilder};
use orgize::{Org, Element};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use chrono::Utc;
use walkdir::WalkDir;

// MCP client imports for Jira integration
use rmcp::{
    model::CallToolRequestParam,
    service::ServiceExt,
    transport::TokioChildProcess,
};
use tokio::process::Command;

/// Memory node representation matching elisp structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryNode {
    pub id: String,
    pub title: String,
    pub content: String,
    pub file: String,
}

/// Complete memory response with required reading context
#[derive(Debug, Serialize, Deserialize)]
pub struct MemoryResponse {
    #[serde(flatten)]
    pub node: MemoryNode,
    #[serde(rename = "required-reading-context")]
    pub required_reading_context: HashMap<String, MemoryNode>,
}

/// Memory type classification
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryType {
    Episodic,
    Semantic,
    Procedural,
    Associative,
    Working,
    Reflective,
    Reference,
}
impl MemoryType {
    fn as_str(&self) -> &'static str {
        match self {
            MemoryType::Episodic => "episodic",
            MemoryType::Semantic => "semantic",
            MemoryType::Procedural => "procedural",
            MemoryType::Associative => "associative",
            MemoryType::Working => "working",
            MemoryType::Reflective => "reflective",
            MemoryType::Reference => "reference",
        }
    }
}
/// Response from create_memory operation
#[derive(Debug, Serialize, Deserialize)]
pub struct CreateMemoryResponse {
    pub id: String,
    pub file: String,
    pub title: String,
}
/// Link types found in Required Reading sections
#[derive(Debug, Clone)]
enum RequiredReadingLink {
    OrgRoamId { id: String, description: String },
    File { path: String, description: String },
    Jira { ticket: String, description: String },
}

/// Find the file containing a specific org-roam node ID
pub async fn find_node_file(id: &str) -> Result<PathBuf> {
    let roam_dir = env::var("ORG_ROAM_DIR")
        .context("ORG_ROAM_DIR environment variable not set")?;
    let roam_path = PathBuf::from(&roam_dir);

    // Search for :ID: {id} in properties drawer (must be near start of file)
    // We'll verify it's in the properties block after finding a match
    let pattern = format!(r"^:ID:\s+{}$", regex::escape(id));
    let matcher = RegexMatcher::new(&pattern)
        .context("Failed to create regex matcher")?;

    let mut searcher = SearcherBuilder::new()
        .line_number(true)
        .build();

    let mut found_file: Option<PathBuf> = None;

    for entry in WalkDir::new(&roam_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("org"))
    {
        let path = entry.path();
        let result = searcher.search_path(
            &matcher,
            path,
            UTF8(|lnum, _line| {
                // Verify the match is in a properties drawer (within first 20 lines)
                if lnum <= 20 {
                    // Read the file and check if this ID is in the first properties block
                    if let Ok(content) = fs::read_to_string(path) {
                        // Check if this ID appears in the first properties drawer
                        let mut in_props = false;
                        for (i, line) in content.lines().enumerate() {
                            if i >= 20 { break; } // Only check first 20 lines
                            
                            if line.trim() == ":PROPERTIES:" {
                                in_props = true;
                            } else if line.trim() == ":END:" {
                                break; // End of first properties drawer
                            } else if in_props && line.trim().starts_with(":ID:") && line.contains(id) {
                                found_file = Some(path.to_path_buf());
                                return Ok(false); // Stop searching
                            }
                        }
                    }
                }
                Ok(true) // Continue searching
            }),
        );

        if result.is_ok() && found_file.is_some() {
            break;
        }
    }

    found_file.context(format!("Node with ID {} not found", id))
}

/// Extract title from org file
fn extract_title(content: &str) -> Option<String> {
    for line in content.lines() {
        if line.starts_with("#+TITLE:") || line.starts_with("#+title:") {
            return Some(line.split(':').nth(1)?.trim().to_string());
        }
    }
    None
}

/// Read a single memory node without processing required reading
pub async fn read_single_node(id: &str) -> Result<MemoryNode> {
    let file_path = find_node_file(id).await?;
    let content = fs::read_to_string(&file_path)
        .context(format!("Failed to read file: {:?}", file_path))?;

    // Escape CLOCK lines to prevent org-clock confusion (matching elisp behavior)
    let content = content.replace("\nCLOCK:", "\n,CLOCK:");

    let title = extract_title(&content)
        .unwrap_or_else(|| format!("Untitled ({})", id));

    Ok(MemoryNode {
        id: id.to_string(),
        title,
        content,
        file: file_path.to_string_lossy().to_string(),
    })
}

/// Extract Required Reading links from org content
fn extract_required_reading_links(content: &str) -> Vec<RequiredReadingLink> {
    let mut links = Vec::new();
    
    // Parse org content
    let org = Org::parse(content);
    
    // State machine for tracking Required Reading section
    let mut in_required_reading = false;
    let mut required_reading_level = 0;
    let mut current_headline_level = 0;
    let mut awaiting_title = false;
    let mut inside_title = false;
    let mut title_text_buffer = String::new();
    
    for event in org.iter() {
        match event {
            orgize::Event::Start(Element::Headline { level }) => {
                current_headline_level = *level;
                awaiting_title = true;
                
                // Check if we're exiting Required Reading section
                // (encountering a same-or-higher level heading while inside RR)
                if in_required_reading && *level <= required_reading_level {
                    in_required_reading = false;
                }
            }
            orgize::Event::Start(Element::Title(_)) => {
                if awaiting_title {
                    inside_title = true;
                    title_text_buffer.clear();
                }
            }
            orgize::Event::End(Element::Title(_)) => {
                if inside_title {
                    // Check if this is the Required Reading heading
                    if title_text_buffer.to_lowercase().contains("required reading") && !in_required_reading {
                        in_required_reading = true;
                        required_reading_level = current_headline_level;
                    }
                    
                    inside_title = false;
                    awaiting_title = false;
                    title_text_buffer.clear();
                }
            }
            orgize::Event::Start(Element::Text { value }) => {
                if inside_title {
                    title_text_buffer.push_str(value);
                }
            }
            orgize::Event::Start(Element::Link(link)) => {
                if in_required_reading {
                    let path = &link.path;
                    let desc = link.desc.as_deref().unwrap_or("(No description)");
                    
                    if let Some(id) = path.strip_prefix("id:") {
                        links.push(RequiredReadingLink::OrgRoamId {
                            id: id.to_string(),
                            description: desc.to_string(),
                        });
                    } else if path.starts_with("file:") || path.starts_with("file+") || path.starts_with('/') {
                        let file_path = if let Some(stripped) = path.strip_prefix("file:") {
                            stripped
                        } else if let Some(stripped) = path.strip_prefix("file+emacs:") {
                            stripped
                        } else if let Some(stripped) = path.strip_prefix("file+sys:") {
                            stripped
                        } else {
                            path
                        };
                        
                        links.push(RequiredReadingLink::File {
                            path: file_path.to_string(),
                            description: desc.to_string(),
                        });
                    } else if let Some(ticket) = path.strip_prefix("jira:") {
                        links.push(RequiredReadingLink::Jira {
                            ticket: ticket.to_string(),
                            description: desc.to_string(),
                        });
                    }
                }
            }
            _ => {
                if !inside_title {
                    awaiting_title = false;
                }
            }
        }
    }
    
    links
}

/// Fetch Jira ticket content via MCP-to-MCP communication
async fn fetch_jira_via_mcp(ticket_key: &str) -> Result<String> {
    // Build command for spawning mcp-remote subprocess
    let mut mcp_remote_command = Command::new("npx");
    mcp_remote_command
        .arg("-y")
        .arg("mcp-remote")
        .arg("https://mcp.atlassian.com/v1/sse")
        .arg("--resource")
        .arg("https://bitwarden.atlassian.net/");
    
    // Connect as MCP client to the remote server (pass owned command)
    let client = ().serve(
        TokioChildProcess::new(mcp_remote_command)
            .context("Failed to spawn mcp-remote subprocess")?
    ).await.context("Failed to connect to Atlassian MCP server")?;
    
    // Call getJiraIssue tool
    // The cloudId for Bitwarden is "bitwarden.atlassian.net" based on the resource URL
    let tool_result = client.call_tool(CallToolRequestParam {
        name: "getJiraIssue".into(),
        arguments: Some(serde_json::json!({
            "cloudId": "bitwarden.atlassian.net",
            "issueIdOrKey": ticket_key,
        }).as_object().cloned().unwrap()),
    }).await.context("Failed to call getJiraIssue tool")?;
    
    // Extract content from the tool result
    let content = tool_result.content
        .into_iter()
        .filter_map(|c| {
            // Match on the annotated content to extract text
            match c.raw {
                rmcp::model::RawContent::Text(text_content) => Some(text_content.text),
                _ => None,
            }
        })
        .collect::<Vec<String>>()
        .join("\n");
    
    // Clean up the client connection
    client.cancel().await?;
    
    Ok(content)
}

/// Process required reading links recursively
fn process_required_reading<'a>(
    links: Vec<RequiredReadingLink>,
    visited_ids: &'a mut HashSet<String>,
    visited_files: &'a mut HashSet<PathBuf>,
    base_file: &'a Path,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = HashMap<String, MemoryNode>> + Send + 'a>> {
    Box::pin(async move {
    let mut results = HashMap::new();
    let roam_dir = env::var("ORG_ROAM_DIR").unwrap_or_default();
    let roam_path = PathBuf::from(roam_dir);

    for link in links {
        match link {
            RequiredReadingLink::OrgRoamId { id, .. } => {
                let id_link = format!("id:{}", id);
                if !visited_ids.contains(&id_link) {
                    visited_ids.insert(id_link.clone());
                    
                    // Recursively read this node
                    if let Ok(child_node) = read_single_node(&id).await {
                        let child_links = extract_required_reading_links(&child_node.content);
                        
                        // Process nested required reading
                        let nested = process_required_reading(
                            child_links,
                            visited_ids,
                            visited_files,
                            Path::new(&child_node.file),
                        ).await;
                        
                        results.insert(child_node.title.clone(), child_node);
                        results.extend(nested);
                    }
                    // Silently skip if node not found
                }
            }
            RequiredReadingLink::File { path, description } => {
                // Resolve file path (handle relative paths)
                let file_path = if Path::new(&path).is_absolute() {
                    PathBuf::from(&path)
                } else {
                    base_file.parent()
                        .unwrap_or(&roam_path)
                        .join(&path)
                };
                
                // Canonicalize and check if already visited
                if let Ok(canonical) = file_path.canonicalize() {
                    if !visited_files.contains(&canonical) && canonical.exists() {
                        visited_files.insert(canonical.clone());
                        
                        // Read file content
                        if let Ok(content) = fs::read_to_string(&canonical) {
                            results.insert(
                                description.clone(),
                                MemoryNode {
                                    id: canonical.to_string_lossy().to_string(),
                                    title: description,
                                    content,
                                    file: canonical.to_string_lossy().to_string(),
                                },
                            );
                        }
                        // Silently skip if file can't be read
                    }
                }
                // Silently skip if path resolution fails
            }
            RequiredReadingLink::Jira { ticket, description } => {
                // Attempt MCP-to-MCP Jira fetch
                if let Ok(jira_content) = fetch_jira_via_mcp(&ticket).await {
                    let jira_title = format!("Jira-{}", ticket);
                    results.insert(
                        jira_title.clone(),
                        MemoryNode {
                            id: ticket.clone(),
                            title: description,
                            content: jira_content,
                            file: format!("jira://{}", ticket),
                        },
                    );
                }
                // Silently skip if Jira fetch fails
            }
        }
    }

    results
    })
}

/// Read memory node by ID with full Required Reading traversal
pub async fn read_memory_node_by_id(id: &str) -> Result<MemoryResponse> {
    // Read the original node
    let original_node = read_single_node(id).await?;
    
    // Extract Required Reading links
    let links = extract_required_reading_links(&original_node.content);
    
    // Process Required Reading recursively
    let mut visited_ids = HashSet::new();
    visited_ids.insert(format!("id:{}", id));
    let mut visited_files = HashSet::new();
    
    let required_reading_context = process_required_reading(
        links,
        &mut visited_ids,
        &mut visited_files,
        Path::new(&original_node.file),
    ).await;
    
    Ok(MemoryResponse {
        node: original_node,
        required_reading_context,
    })
}

/// Generate a slug from a title (lowercase, non-alphanumeric to dashes)
fn generate_slug(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Format a timestamp in org-mode format: <YYYY-MM-DD HH:MM>
fn org_timestamp() -> String {
    let now = Utc::now();
    format!("<{}>", now.format("%Y-%m-%d %H:%M"))
}

/// Create a new org-roam memory node
pub async fn create_memory(
    title: String,
    memory_type: MemoryType,
    tags: Vec<String>,
    aliases: Vec<String>,
    content: String,
) -> Result<CreateMemoryResponse> {
    // Validate inputs
    if title.trim().is_empty() {
        anyhow::bail!("Title must be a non-empty string");
    }
    
    if tags.is_empty() {
        anyhow::bail!("At least one tag is required");
    }
    
    if aliases.is_empty() {
        anyhow::bail!("At least one alias is required");
    }
    
    // Generate node metadata
    let id = Uuid::new_v4().to_string().to_uppercase();
    let slug = generate_slug(&title);
    let timestamp = Utc::now();
    let filename = format!(
        "{}.{}.org",
        timestamp.format("%Y-%m-%d-%H-%M-%S"),
        slug
    );
    
    // Get org-roam directory
    let roam_dir = env::var("ORG_ROAM_DIR")
        .context("ORG_ROAM_DIR environment variable not set")?;
    let file_path = PathBuf::from(roam_dir).join(&filename);
    
    // Format timestamps
    let created_timestamp = org_timestamp();
    let modified_timestamp = created_timestamp.clone();
    
    // Build aliases string: "alias1" "alias2" "alias3"
    let aliases_str = aliases
        .iter()
        .map(|a| format!("\"{}\"", a))
        .collect::<Vec<_>>()
        .join(" ");
    
    // Build filetags: memory-type tag1 tag2 tag3
    let mut all_tags = vec![memory_type.as_str().to_string()];
    all_tags.extend(tags.iter().map(|t| t.to_lowercase()));
    let filetags = all_tags.join(" ");
    
    // Build org file content
    let org_content = format!(
        ":PROPERTIES:\n\
         :ID: {id}\n\
         :ROAM_ALIASES: {aliases}\n\
         :CREATED: {created}\n\
         :LAST_MODIFIED: {modified}\n\
         :END:\n\
         #+TITLE: {title}\n\
         #+FILETAGS: {filetags}\n\
         \n\
         {content}\n",
        id = id,
        aliases = aliases_str,
        created = created_timestamp,
        modified = modified_timestamp,
        title = title,
        filetags = filetags,
        content = content
    );
    
    // Write file
    fs::write(&file_path, org_content)
        .context(format!("Failed to write file: {:?}", file_path))?;
    
    Ok(CreateMemoryResponse {
        id,
        file: file_path.to_string_lossy().to_string(),
        title,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// Create a test org-roam directory with sample files
    fn setup_test_roam_dir() -> TempDir {
        let temp_dir = TempDir::new().unwrap();
        
        // Create a test node file with proper properties block
        let test_file = temp_dir.path().join("test-node.org");
        fs::write(&test_file, r#":PROPERTIES:
:ID: TEST-1234-5678-9012-ABCD
:ROAM_TAGS: test
:END:
#+TITLE: Test Node

* Required Reading
- [[id:OTHER-ID][Other Node]]
- [[file:/tmp/some-file.txt][Some File]]

Test content here.
"#).unwrap();
        
        temp_dir
    }

    #[tokio::test]
    async fn test_find_node_file() {
        let temp_dir = setup_test_roam_dir();
        env::set_var("ORG_ROAM_DIR", temp_dir.path());
        
        let result = find_node_file("TEST-1234-5678-9012-ABCD").await;
        assert!(result.is_ok(), "Should find the test node file");
        
        let file_path = result.unwrap();
        assert!(file_path.ends_with("test-node.org"));
    }

    #[tokio::test]
    async fn test_find_nonexistent_node() {
        let temp_dir = setup_test_roam_dir();
        env::set_var("ORG_ROAM_DIR", temp_dir.path());
        
        let result = find_node_file("NONEXISTENT-ID").await;
        assert!(result.is_err(), "Should not find nonexistent node");
    }

    #[tokio::test]
    async fn test_extract_title() {
        let content = r#":PROPERTIES:
:ID: TEST-ID
:END:
#+TITLE: My Test Title

Content here"#;
        
        let title = extract_title(content);
        assert_eq!(title, Some("My Test Title".to_string()));
    }

    #[tokio::test]
    async fn test_read_single_node() {
        let temp_dir = setup_test_roam_dir();
        env::set_var("ORG_ROAM_DIR", temp_dir.path());
        
        let result = read_single_node("TEST-1234-5678-9012-ABCD").await;
        assert!(result.is_ok(), "Should read the test node");
        
        let node = result.unwrap();
        assert_eq!(node.id, "TEST-1234-5678-9012-ABCD");
        assert_eq!(node.title, "Test Node");
        assert!(node.content.contains("Test content here"));
    }

    #[test]
    fn test_extract_required_reading_links_basic() {
        let content = r#"
* Required Reading
- [[id:NODE-1][First Node]]
- [[id:NODE-2][Second Node]]

* Body Section
- [[id:BODY-NODE][Body Link]]
"#;
        
        let links = extract_required_reading_links(content);
        assert_eq!(links.len(), 2, "Should extract exactly 2 RR links");
        
        match &links[0] {
            RequiredReadingLink::OrgRoamId { id, description } => {
                assert_eq!(id, "NODE-1");
                assert_eq!(description, "First Node");
            }
            _ => panic!("Expected OrgRoamId link"),
        }
    }

    #[test]
    fn test_extract_required_reading_ignores_body_links() {
        let content = r#"
* Required Reading
- [[id:RR-NODE][RR Link]]

* Body Section
- [[id:BODY-NODE-1][Body Link 1]]
- [[id:BODY-NODE-2][Body Link 2]]

* Another Section
- [[id:BODY-NODE-3][Body Link 3]]
"#;
        
        let links = extract_required_reading_links(content);
        assert_eq!(links.len(), 1, "Should only extract RR link, not body links");
        
        match &links[0] {
            RequiredReadingLink::OrgRoamId { id, .. } => {
                assert_eq!(id, "RR-NODE");
            }
            _ => panic!("Expected OrgRoamId link"),
        }
    }

    #[test]
    fn test_extract_required_reading_section_boundary() {
        let content = r#"
* Required Reading
- [[id:RR-NODE-1][First RR]]
- [[id:RR-NODE-2][Second RR]]

* Next Section (same level ends RR)
- [[id:AFTER-RR][Should not be included]]
"#;
        
        let links = extract_required_reading_links(content);
        assert_eq!(links.len(), 2, "Should stop at same-level heading");
    }

    #[test]
    fn test_extract_required_reading_case_insensitive() {
        let content = r#"
* required reading
- [[id:NODE-1][Link 1]]

* REQUIRED READING
- [[id:NODE-2][Link 2]]
"#;
        
        let links = extract_required_reading_links(content);
        // Should find first "required reading" heading and extract its link
        assert!(links.len() >= 1, "Should match case-insensitive heading");
    }

    #[test]
    fn test_extract_required_reading_multiple_link_types() {
        let content = r#"
* Required Reading
- [[id:NODE-1][Org Node]]
- [[file:/tmp/test.txt][File Link]]
- [[jira:TICKET-123][Jira Ticket]]
"#;
        
        let links = extract_required_reading_links(content);
        assert_eq!(links.len(), 3, "Should extract all link types");
        
        // Verify link types
        assert!(matches!(links[0], RequiredReadingLink::OrgRoamId { .. }));
        assert!(matches!(links[1], RequiredReadingLink::File { .. }));
        assert!(matches!(links[2], RequiredReadingLink::Jira { .. }));
    }

    #[test]
    fn test_extract_required_reading_nested_headings() {
        let content = r#"
* Required Reading
- [[id:RR-NODE-1][Top Level]]

** Sub-heading in RR
- [[id:RR-NODE-2][Nested Link]]

* Different Section
- [[id:BODY-NODE][Not in RR]]
"#;
        
        let links = extract_required_reading_links(content);
        assert_eq!(links.len(), 2, "Should include nested heading links");
    }
}
