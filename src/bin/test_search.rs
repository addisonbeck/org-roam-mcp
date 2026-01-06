use org_roam_mcp::org_roam;
use std::env;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: test_search <node-id>");
        std::process::exit(1);
    }
    
    let node_id = &args[1];
    
    match org_roam::find_node_file(node_id).await {
        Ok(path) => {
            println!("✅ Found node file: {}", path.display());
            
            match org_roam::read_single_node(node_id).await {
                Ok(node) => {
                    println!("✅ Successfully read node:");
                    println!("   ID: {}", node.id);
                    println!("   Title: {}", node.title);
                    println!("   File: {}", node.file);
                    println!("   Content length: {} bytes", node.content.len());
                }
                Err(e) => {
                    eprintln!("❌ Failed to read node: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Err(e) => {
            eprintln!("❌ Failed to find node: {}", e);
            std::process::exit(1);
        }
    }
}
