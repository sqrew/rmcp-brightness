//! rmcp-brightness: MCP server for screen brightness control (Linux/Windows)
//!
//! Uses the brightness crate to control display backlight brightness.
//! Note: macOS is not supported by the underlying crate.

use brightness::{brightness_devices, Brightness};
use futures::TryStreamExt;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters, ServerHandler},
    model::*,
    ErrorData as McpError,
    ServiceExt,
};
use schemars::JsonSchema;
use serde::Deserialize;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

// === Parameter Types ===

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeviceParams {
    /// Device name (optional - uses first device if not specified)
    pub device: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetBrightnessParams {
    /// Brightness level (0-100 percent)
    pub brightness: u32,
    /// Device name (optional - uses first device if not specified)
    pub device: Option<String>,
}

// === Server ===

#[derive(Debug)]
pub struct BrightnessServer {
    pub tool_router: ToolRouter<Self>,
}

impl Default for BrightnessServer {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

#[rmcp::tool_router]
impl BrightnessServer {
    #[rmcp::tool(description = "List all brightness-controllable devices (displays/backlights)")]
    pub async fn list_brightness_devices(&self) -> Result<CallToolResult, McpError> {
        let devices: Vec<String> = match brightness_devices()
            .try_filter_map(|dev| async move {
                match dev.device_name().await {
                    Ok(name) => Ok(Some(name)),
                    Err(_) => Ok(None),
                }
            })
            .try_collect()
            .await
        {
            Ok(d) => d,
            Err(e) => {
                return Ok(CallToolResult::success(vec![Content::text(format!(
                    "Failed to list devices: {}",
                    e
                ))]))
            }
        };

        if devices.is_empty() {
            Ok(CallToolResult::success(vec![Content::text(
                "No brightness devices found",
            )]))
        } else {
            Ok(CallToolResult::success(vec![Content::text(format!(
                "{} brightness device(s):\n{}",
                devices.len(),
                devices.join("\n")
            ))]))
        }
    }

    #[rmcp::tool(description = "Get current brightness level (0-100%) for a device")]
    pub async fn get_brightness(
        &self,
        Parameters(params): Parameters<DeviceParams>,
    ) -> Result<CallToolResult, McpError> {
        let mut devices = brightness_devices();

        while let Ok(Some(dev)) = devices.try_next().await {
            let name = match dev.device_name().await {
                Ok(n) => n,
                Err(_) => continue,
            };

            // If device specified, check if this is the one
            if let Some(ref target) = params.device {
                if !name.to_lowercase().contains(&target.to_lowercase()) {
                    continue;
                }
            }

            // Found the device (or first one if none specified)
            match dev.get().await {
                Ok(brightness) => {
                    return Ok(CallToolResult::success(vec![Content::text(format!(
                        "{}: {}%",
                        name, brightness
                    ))]))
                }
                Err(e) => {
                    return Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to get brightness for {}: {}",
                        name, e
                    ))]))
                }
            }
        }

        Ok(CallToolResult::success(vec![Content::text(
            match params.device {
                Some(d) => format!("Device '{}' not found", d),
                None => "No brightness devices found".to_string(),
            },
        )]))
    }

    #[rmcp::tool(description = "Set brightness level (0-100%) for a device")]
    pub async fn set_brightness(
        &self,
        Parameters(params): Parameters<SetBrightnessParams>,
    ) -> Result<CallToolResult, McpError> {
        let brightness = params.brightness.min(100);
        let mut devices = brightness_devices();

        while let Ok(Some(mut dev)) = devices.try_next().await {
            let name = match dev.device_name().await {
                Ok(n) => n,
                Err(_) => continue,
            };

            // If device specified, check if this is the one
            if let Some(ref target) = params.device {
                if !name.to_lowercase().contains(&target.to_lowercase()) {
                    continue;
                }
            }

            // Found the device (or first one if none specified)
            match dev.set(brightness).await {
                Ok(()) => {
                    return Ok(CallToolResult::success(vec![Content::text(format!(
                        "{}: brightness set to {}%",
                        name, brightness
                    ))]))
                }
                Err(e) => {
                    return Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to set brightness for {}: {}",
                        name, e
                    ))]))
                }
            }
        }

        Ok(CallToolResult::success(vec![Content::text(
            match params.device {
                Some(d) => format!("Device '{}' not found", d),
                None => "No brightness devices found".to_string(),
            },
        )]))
    }
}

#[rmcp::tool_handler]
impl ServerHandler for BrightnessServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation::from_build_env(),
            instructions: Some(
                "Screen brightness control. List devices, get/set brightness (0-100%). Linux and Windows only."
                    .into(),
            ),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();

    tracing::info!("Starting rmcp-brightness server");

    let server = BrightnessServer::new();
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;

    tracing::info!("rmcp-brightness server stopped");
    Ok(())
}
