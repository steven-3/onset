use crate::http::{ConnectionVerdict, cut_off};
use inflect_core::{InflectError, copy};

/// Why a request to the plan was not answered. Holds words of ours and codes, never what the
/// server wrote, which could repeat a token or the dictation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    Deadline,
    Cancelled,
    SignedOut,
    SignInAgain,
    PlanOff,
    LimitReached,
    NotEligible,
    CutOff,
    /// OpenAI has no such model for this account.
    WrongModel(String),
    /// Worth another try later.
    Unreachable(String),
    Refused(String),
}

impl Failure {
    fn detail(&self) -> String {
        match self {
            Self::Deadline => "request deadline expired".to_owned(),
            Self::Cancelled => "request cancelled".to_owned(),
            Self::SignedOut => copy::CHATGPT_SIGNED_OUT.to_owned(),
            Self::SignInAgain => copy::CHATGPT_SIGN_IN_AGAIN_ABOUT.to_owned(),
            Self::PlanOff => copy::CHATGPT_PLAN_OFF_ABOUT.to_owned(),
            Self::LimitReached => {
                format!("{}. {}", copy::CHATGPT_LIMIT, copy::CHATGPT_LIMIT_ABOUT)
            }
            Self::NotEligible => copy::CHATGPT_NOT_ELIGIBLE.to_owned(),
            Self::CutOff => cut_off().to_string(),
            Self::WrongModel(detail) | Self::Unreachable(detail) | Self::Refused(detail) => {
                detail.clone()
            }
        }
    }

    pub fn verdict(&self) -> ConnectionVerdict {
        let detail = self.detail();
        match self {
            Self::WrongModel(_) => ConnectionVerdict::WrongModel { detail },
            Self::Deadline | Self::Unreachable(_) => ConnectionVerdict::Unreachable { detail },
            _ => ConnectionVerdict::NotAvailable { detail },
        }
    }
}

impl From<Failure> for InflectError {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::CutOff => cut_off(),
            Failure::Deadline | Failure::Unreachable(_) => Self::Network(failure.detail()),
            _ => Self::Llm(failure.detail()),
        }
    }
}

/// Transport errors of `http.rs`, whose words are ours.
impl From<InflectError> for Failure {
    fn from(error: InflectError) -> Self {
        match error {
            InflectError::Network(message) if message.contains("deadline expired") => {
                Self::Deadline
            }
            InflectError::Network(message) => Self::Unreachable(message),
            other => Self::Refused(other.to_string()),
        }
    }
}
