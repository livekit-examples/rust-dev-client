use super::{Auth, e2ee_options};
use async_trait::async_trait;
use livekit::prelude::RoomOptions;
use livekit_api::access_token::{AccessToken, VideoGrants};
use livekit_protocol::{RoomAgentDispatch, RoomConfiguration};
use livekit_session::{Session, SessionOptions};
use livekit_token_source::{
    TokenSourceError, TokenSourceFixed, TokenSourceResponse, TokenSourceResult,
    development_token_server, literal,
};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::Duration;

/// How a session with an agent joins its room: an agent session, or the call
/// of a thread.
#[derive(Clone)]
pub struct CallSettings {
    /// The shared E2EE key, if encryption is enabled.
    pub e2ee_key: Option<String>,
    /// Capture the microphone and play the agent's audio through the
    /// platform's audio devices; off for a conversation by text alone.
    pub voice: bool,
    pub agent_connect_timeout: Duration,
}

impl CallSettings {
    /// `options`, whose token source is already set, changed as the settings say.
    pub fn apply(&self, options: SessionOptions) -> SessionOptions {
        let mut room_options = RoomOptions::default();
        room_options.encryption = e2ee_options(self.e2ee_key.as_deref());
        options
            .with_agent_connect_timeout(self.agent_connect_timeout)
            .with_room_options(room_options)
            .with_platform_audio(self.voice)
    }
}

/// Settings for starting an agent session, entered on the connect screen.
#[derive(Clone)]
pub struct AgentConnectSettings {
    pub auth: Auth,
    pub call: CallSettings,
}

/// A session that connects as the settings say; nothing happens until it is
/// started.
impl From<&AgentConnectSettings> for Session {
    fn from(settings: &AgentConnectSettings) -> Self {
        let options = match settings.auth.clone() {
            Auth::Token { url, token } => SessionOptions::new_fixed_source(literal(url, token)),
            Auth::ApiKey(token_source) => SessionOptions::new_fixed_source(token_source),
            Auth::DevelopmentTokenServer {
                token_server_id,
                options: fetch_options,
            } => SessionOptions::new_configurable_source(
                development_token_server(token_server_id),
                fetch_options,
            ),
        };
        Session::new(settings.call.apply(options))
    }
}

/// Mints a join token locally from API credentials.
#[derive(Clone, Debug)]
pub struct LocalTokenSource {
    pub url: String,
    pub api_key: String,
    pub api_secret: String,
    pub identity: String,
    /// The room to join, or `None` for a new `agent-<random>` room per fetch,
    /// so that every session start dispatches the agent again.
    pub room: Option<String>,
    /// Empty to dispatch no agent explicitly, leaving it to automatic dispatch.
    pub agent_name: String,
    pub agent_metadata: String,
    /// Empty to target the agent's production deployment.
    pub agent_deployment: String,
}

impl LocalTokenSource {
    /// A join token for the room, dispatching the agent if the room is new.
    fn mint(&self) -> Result<String, String> {
        let room = self.room.clone().unwrap_or_else(random_room_name);
        let mut token = AccessToken::with_api_key(&self.api_key, &self.api_secret)
            .with_identity(&self.identity)
            .with_name(&self.identity)
            .with_grants(VideoGrants {
                room_join: true,
                room,
                ..Default::default()
            });
        if !self.agent_name.is_empty() {
            token = token.with_room_config(RoomConfiguration {
                agents: vec![RoomAgentDispatch {
                    agent_name: self.agent_name.clone(),
                    metadata: self.agent_metadata.clone(),
                    deployment: self.agent_deployment.clone(),
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
        token.to_jwt().map_err(|e| e.to_string())
    }
}

#[async_trait]
impl TokenSourceFixed for LocalTokenSource {
    async fn fetch(&self) -> TokenSourceResult<TokenSourceResponse> {
        let participant_token = self.mint().map_err(|body| TokenSourceError::Server {
            // `TokenSourceError` has no variant for local failures.
            status: 0,
            body: format!("failed to mint token: {body}"),
        })?;
        Ok(TokenSourceResponse {
            server_url: self.url.clone(),
            participant_token,
        })
    }
}

/// A room name unlikely to exist yet, so the agent is dispatched into it.
fn random_room_name() -> String {
    // Every `RandomState` is seeded differently, which is all the randomness needed here.
    let suffix = RandomState::new().build_hasher().finish() as u32;
    format!("agent-{suffix:08x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use livekit_api::access_token::TokenVerifier;

    fn source(agent_name: &str) -> LocalTokenSource {
        LocalTokenSource {
            url: "ws://localhost:7880".to_string(),
            api_key: "devkey".to_string(),
            api_secret: "secret".to_string(),
            identity: "participant-0".to_string(),
            room: None,
            agent_name: agent_name.to_string(),
            agent_metadata: "{}".to_string(),
            agent_deployment: String::new(),
        }
    }

    fn claims(response: &TokenSourceResponse) -> livekit_api::access_token::Claims {
        TokenVerifier::with_api_key("devkey", "secret")
            .verify(&response.participant_token)
            .expect("minted token verifies")
    }

    #[tokio::test]
    async fn every_fetch_uses_a_new_room() {
        let source = source("my-agent");
        let first = claims(&source.fetch().await.unwrap());
        let second = claims(&source.fetch().await.unwrap());
        assert!(first.video.room.starts_with("agent-"));
        assert_ne!(first.video.room, second.video.room);
    }

    #[tokio::test]
    async fn a_named_room_is_joined_as_is() {
        let source = LocalTokenSource {
            room: Some("dev-room".to_string()),
            ..source("my-agent")
        };
        let first = claims(&source.fetch().await.unwrap());
        let second = claims(&source.fetch().await.unwrap());
        assert_eq!(first.video.room, "dev-room");
        assert_eq!(second.video.room, "dev-room");
    }

    #[tokio::test]
    async fn dispatches_the_named_agent() {
        let response = source("my-agent").fetch().await.unwrap();
        let agents = claims(&response).room_config.unwrap().agents;
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].agent_name, "my-agent");
        assert_eq!(agents[0].metadata, "{}");
        assert_eq!(agents[0].deployment, "");
    }

    #[tokio::test]
    async fn targets_the_named_deployment() {
        let source = LocalTokenSource {
            agent_deployment: "preview".to_string(),
            ..source("my-agent")
        };
        let response = source.fetch().await.unwrap();
        let agents = claims(&response).room_config.unwrap().agents;
        assert_eq!(agents[0].deployment, "preview");
    }

    #[tokio::test]
    async fn no_agent_name_dispatches_nothing() {
        let response = source("").fetch().await.unwrap();
        assert!(claims(&response).room_config.is_none());
    }
}
