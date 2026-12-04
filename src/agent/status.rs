use crate::ui::status_badge::StatusBadge;
use livekit_session::{AgentActivity, AgentFailure, AgentState};

/// What the UI shows of the agent: [`AgentState`] without its tracks, so a
/// frame copies it out of the session state instead of cloning them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    Disconnected,
    Connecting,
    Joined(AgentActivity),
    TimedOut,
    Left,
    /// A state this client does not know yet.
    Unknown,
}

impl AgentStatus {
    pub fn is_joined(self) -> bool {
        matches!(self, Self::Joined(_))
    }

    pub fn is_speaking(self) -> bool {
        self == Self::Joined(AgentActivity::Speaking)
    }
}

impl From<&AgentState> for AgentStatus {
    fn from(state: &AgentState) -> Self {
        match state {
            AgentState::Disconnected => Self::Disconnected,
            AgentState::Connecting => Self::Connecting,
            AgentState::Joined(agent) => Self::Joined(agent.activity()),
            AgentState::Failed(AgentFailure::Timeout { .. }) => Self::TimedOut,
            AgentState::Failed(AgentFailure::Left { .. }) => Self::Left,
            _ => Self::Unknown,
        }
    }
}

impl From<AgentStatus> for StatusBadge {
    fn from(status: AgentStatus) -> Self {
        match status {
            AgentStatus::Disconnected => StatusBadge::muted("Agent disconnected"),
            AgentStatus::Connecting => StatusBadge::neutral("Waiting for agent..."),
            AgentStatus::Joined(activity) => StatusBadge::from(activity),
            AgentStatus::TimedOut => StatusBadge::error("Agent did not connect in time"),
            AgentStatus::Left => StatusBadge::error("Agent left"),
            AgentStatus::Unknown => StatusBadge::neutral("Agent state unknown"),
        }
    }
}

impl From<AgentActivity> for StatusBadge {
    fn from(activity: AgentActivity) -> Self {
        match activity {
            AgentActivity::Initializing => StatusBadge::neutral("Agent initializing"),
            AgentActivity::Idle => StatusBadge::neutral("Agent idle"),
            AgentActivity::Listening => StatusBadge::ok("Agent listening"),
            AgentActivity::Thinking => StatusBadge::ok("Agent thinking"),
            AgentActivity::Speaking => StatusBadge::ok("Agent speaking"),
            activity => StatusBadge::neutral(format!("Agent {activity:?}")),
        }
    }
}
