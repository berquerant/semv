use crate::proc::{ProcessOptions, process_versions};
use crate::ver::{ParsedSemver, VersionInfo};
use rmcp::{
    ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, ErrorData},
    tool, tool_router,
    transport::io::stdio,
};
use schemars::JsonSchema;
use semver::VersionReq;
use serde::Deserialize;

#[derive(Clone, Default)]
pub struct SemvMcpServer;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SemvParams {
    /// List of version strings to process.
    pub targets: Vec<String>,
    /// Sort results in ascending order.
    pub sort: Option<bool>,
    /// Sort results in descending order.
    pub reverse_sort: Option<bool>,
    /// Verbose JSON output for each version.
    pub verbose: Option<bool>,
    /// SemVer version requirement filter (e.g., '>=1.2.0, <2.0.0').
    pub requirement: Option<String>,
    /// Display non-semver strings only.
    pub nonsemver: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ParseSemverParams {
    /// The version string to parse.
    pub target: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MatchRequirementParams {
    /// The version string to check.
    pub version: String,
    /// The SemVer requirement expression.
    pub requirement: String,
}

#[tool_router(server_handler)]
impl SemvMcpServer {
    /// Filter, sort, and inspect SemVer strings with optional version requirements.
    #[tool(
        name = "semv",
        description = "Inspect, filter, and sort SemVer strings. Supports requirement matching, reverse sorting, and verbose JSON output.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    pub async fn semv(
        &self,
        Parameters(params): Parameters<SemvParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = if let Some(req_str) = params.requirement {
            Some(VersionReq::parse(&req_str).map_err(|e| {
                ErrorData::invalid_params(
                    format!("Invalid version requirement '{}': {}", req_str, e),
                    None,
                )
            })?)
        } else {
            None
        };

        let options = ProcessOptions {
            sort: params.sort.unwrap_or(false),
            reverse_sort: params.reverse_sort.unwrap_or(false),
            filter_non_semver: params.nonsemver.unwrap_or(false),
            requirement: req,
            verbose: params.verbose.unwrap_or(false),
        };

        let output_iter = process_versions(Box::new(params.targets.into_iter()), options);
        let results: Vec<String> = output_iter.collect();
        let content_text = results.join("\n");
        Ok(CallToolResult::success(vec![ContentBlock::text(
            content_text,
        )]))
    }

    /// Parse a version string and return detailed SemVer components.
    #[tool(
        name = "parse_semver",
        description = "Parse a version string (with optional leading 'v') and return its major, minor, patch, pre-release, and build metadata.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    pub async fn parse_semver(
        &self,
        Parameters(params): Parameters<ParseSemverParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let info = VersionInfo::parse(&params.target);
        let parsed = ParsedSemver::from(&info);
        let json_str = serde_json::to_string(&parsed).map_err(|e| {
            ErrorData::internal_error(format!("Failed to serialize result: {}", e), None)
        })?;
        Ok(CallToolResult::success(vec![ContentBlock::text(json_str)]))
    }

    /// Check if a version string matches a given SemVer requirement.
    #[tool(
        name = "match_requirement",
        description = "Test whether a version string satisfies a SemVer requirement (e.g. '>=1.0.0, <2.0.0').",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    pub async fn match_requirement(
        &self,
        Parameters(params): Parameters<MatchRequirementParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let req = VersionReq::parse(&params.requirement).map_err(|e| {
            ErrorData::invalid_params(
                format!(
                    "Invalid version requirement '{}': {}",
                    params.requirement, e
                ),
                None,
            )
        })?;
        let info = VersionInfo::parse(&params.version);
        if let Some(v) = info.version {
            let matched = req.matches(&v);
            Ok(CallToolResult::success(vec![ContentBlock::text(
                matched.to_string(),
            )]))
        } else {
            Err(ErrorData::invalid_params(
                format!("'{}' is not a valid semver string", params.version),
                None,
            ))
        }
    }
}

pub async fn run_mcp_server() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let service = SemvMcpServer;
    let (stdin, stdout) = stdio();
    let running = service.serve((stdin, stdout)).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_mcp_semv_filter_and_sort() {
        let server = SemvMcpServer;
        let params = SemvParams {
            targets: vec![
                "invalid".to_string(),
                "1.3.0".to_string(),
                "0.2.0".to_string(),
                "2.0.0".to_string(),
            ],
            sort: Some(true),
            reverse_sort: None,
            verbose: None,
            requirement: None,
            nonsemver: None,
        };
        let result = server.semv(Parameters(params)).await.unwrap();
        assert_eq!(result.content.len(), 1);
        if let ContentBlock::Text(t) = &result.content[0] {
            assert_eq!(t.text, "0.2.0\n1.3.0\n2.0.0");
        } else {
            panic!("Expected text content");
        }
    }

    #[tokio::test]
    async fn test_mcp_semv_requirement() {
        let server = SemvMcpServer;
        let params = SemvParams {
            targets: vec![
                "1.0.0".to_string(),
                "1.2.5".to_string(),
                "2.0.0".to_string(),
            ],
            sort: None,
            reverse_sort: None,
            verbose: None,
            requirement: Some(">=1.2.0, <2.0.0".to_string()),
            nonsemver: None,
        };
        let result = server.semv(Parameters(params)).await.unwrap();
        if let ContentBlock::Text(t) = &result.content[0] {
            assert_eq!(t.text, "1.2.5");
        } else {
            panic!("Expected text content");
        }
    }

    #[tokio::test]
    async fn test_mcp_parse_semver() {
        let server = SemvMcpServer;
        let params = ParseSemverParams {
            target: "v1.2.3-alpha.1+build.12".to_string(),
        };
        let result = server.parse_semver(Parameters(params)).await.unwrap();
        if let ContentBlock::Text(t) = &result.content[0] {
            let parsed: ParsedSemver = serde_json::from_str(&t.text).unwrap();
            assert!(parsed.is_valid);
            assert_eq!(parsed.original, "v1.2.3-alpha.1+build.12");
            assert_eq!(parsed.major, Some(1));
            assert_eq!(parsed.minor, Some(2));
            assert_eq!(parsed.patch, Some(3));
            assert_eq!(parsed.pre, Some("alpha.1".to_string()));
            assert_eq!(parsed.build, Some("build.12".to_string()));
        } else {
            panic!("Expected text content");
        }
    }

    #[tokio::test]
    async fn test_mcp_match_requirement() {
        let server = SemvMcpServer;
        let params = MatchRequirementParams {
            version: "1.5.0".to_string(),
            requirement: ">=1.0.0, <2.0.0".to_string(),
        };
        let result = server.match_requirement(Parameters(params)).await.unwrap();
        if let ContentBlock::Text(t) = &result.content[0] {
            assert_eq!(t.text, "true");
        } else {
            panic!("Expected text content");
        }

        let params_no_match = MatchRequirementParams {
            version: "2.1.0".to_string(),
            requirement: ">=1.0.0, <2.0.0".to_string(),
        };
        let result_no_match = server
            .match_requirement(Parameters(params_no_match))
            .await
            .unwrap();
        if let ContentBlock::Text(t) = &result_no_match.content[0] {
            assert_eq!(t.text, "false");
        } else {
            panic!("Expected text content");
        }
    }

    #[test]
    fn test_tool_annotations() {
        let tools = SemvMcpServer::tool_router().list_all();
        let expected_names = ["semv", "parse_semver", "match_requirement"];
        assert_eq!(tools.len(), expected_names.len());
        for name in expected_names {
            let tool = tools
                .iter()
                .find(|t| t.name == name)
                .unwrap_or_else(|| panic!("missing tool {name}"));
            let annotations = tool
                .annotations
                .as_ref()
                .unwrap_or_else(|| panic!("missing annotations on tool {name}"));
            assert_eq!(annotations.read_only_hint, Some(true), "{name}");
            assert_eq!(annotations.idempotent_hint, Some(true), "{name}");
            assert_eq!(annotations.open_world_hint, Some(false), "{name}");
            assert!(annotations.destructive_hint.is_none(), "{name}");
            assert!(annotations.title.is_none(), "{name}");
        }
    }
}
