//! Spike S5a: stdio MCP server with rmcp (tokio current-thread), one ROST-like tool.
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
pub struct ContextRequest {
    #[schemars(description = "Search terms: identifiers, file-name words, domain terms")]
    pub query: String,
    #[schemars(description = "Hard output byte cap")]
    pub max_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Rost {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Rost {
    fn new() -> Self { Self { tool_router: Self::tool_router() } }

    #[tool(description = "Ranked, byte-capped code context for search terms. Lexical matching, not semantic.")]
    fn rost_context(&self, Parameters(r): Parameters<ContextRequest>) -> String {
        // Stand-in for app::context; returns a JSON envelope.
        serde_json::json!({"schema": "rost.context/1", "query": r.query, "limits": {"max_bytes": r.max_bytes.unwrap_or(16384)}, "result": {"items": []}}).to_string()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Rost {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions("Repository facts. Matching is lexical; pass identifiers and keywords.")
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let running = Rost::new().serve(stdio()).await?;
        running.waiting().await?;
        Ok(())
    })
}
