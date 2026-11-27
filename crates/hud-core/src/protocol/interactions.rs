use super::{AgentKind, ApprovalOutcome, RiskLevel, RuleScope};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub id: String,
    pub session_id: String,
    pub agent: AgentKind,
    pub cwd: Option<String>,
    pub tool_name: String,
    pub summary: String,
    pub raw_args: serde_json::Value,
    pub risk_level: RiskLevel,
    pub risk_reason: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    #[serde(default)]
    pub interaction: ApprovalInteraction,
    #[serde(default)]
    pub allows_session_rule: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalInteraction {
    #[default]
    Tool,
    Question {
        questions: Vec<ApprovalQuestion>,
    },
    Plan {
        plan: String,
    },
}

impl ApprovalInteraction {
    pub fn for_hook(agent: AgentKind, tool: &str, input: &Value) -> Option<Self> {
        let question = tool.eq_ignore_ascii_case("AskUserQuestion")
            || tool.eq_ignore_ascii_case("ask_user_question");
        let plan = tool.eq_ignore_ascii_case("ExitPlanMode")
            || tool.eq_ignore_ascii_case("exit_plan_mode");
        match (agent, question, plan) {
            (AgentKind::ClaudeCode | AgentKind::Codex | AgentKind::ZCode, true, _) => {
                Some(Self::Question {
                    questions: parse_questions(&input["questions"])?,
                })
            }
            (AgentKind::ClaudeCode, _, true) => Some(Self::Plan {
                plan: nonempty(&input["plan"])?.chars().take(48_000).collect(),
            }),
            (_, true, _) | (_, _, true) => None,
            _ => Some(Self::Tool),
        }
    }

    pub fn permits(&self, decision: &ApprovalDecision) -> bool {
        match (self, decision) {
            (_, ApprovalDecision::Fallback) => true,
            (
                Self::Tool,
                ApprovalDecision::AllowOnce
                | ApprovalDecision::AlwaysAllowSession
                | ApprovalDecision::Deny { .. },
            ) => true,
            (Self::Plan { .. }, ApprovalDecision::ApprovePlan { .. }) => true,
            (Self::Plan { .. }, ApprovalDecision::KeepPlanning { message }) => {
                message.len() <= 16_384
            }
            (Self::Question { questions }, ApprovalDecision::Answer { answers }) => {
                answers.iter().all(|(key, answer)| {
                    questions
                        .iter()
                        .find(|question| question.key == *key)
                        .is_some_and(|question| question.accepts(answer))
                })
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalQuestion {
    pub key: String,
    pub question: String,
    pub header: Option<String>,
    pub options: Vec<ApprovalQuestionOption>,
    pub multi_select: bool,
}

impl ApprovalQuestion {
    fn accepts(&self, answer: &ApprovalAnswer) -> bool {
        let custom_ok = answer.custom.as_ref().is_none_or(|text| {
            let trimmed = text.trim();
            !trimmed.is_empty() && text.len() <= 16_384
        });
        let count = answer.selected.len() + usize::from(answer.custom.is_some());
        custom_ok
            && count > 0
            && (self.multi_select || count == 1)
            && answer.selected.iter().collect::<HashSet<_>>().len() == answer.selected.len()
            && answer
                .selected
                .iter()
                .all(|label| self.options.iter().any(|opt| &opt.label == label))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalQuestionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalAnswer {
    pub selected: Vec<String>,
    pub custom: Option<String>,
}

impl ApprovalAnswer {
    pub fn text(&self) -> String {
        self.selected
            .iter()
            .map(String::as_str)
            .chain(self.custom.as_deref().map(str::trim))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

fn parse_questions(value: &Value) -> Option<Vec<ApprovalQuestion>> {
    let questions = value
        .as_array()
        .filter(|list| !list.is_empty() && list.len() <= 20)?;
    let mut keys = HashSet::new();
    let mut prompts = HashSet::new();
    questions
        .iter()
        .map(|item| {
            let question = nonempty(&item["question"])?;
            let key = nonempty(&item["id"]).unwrap_or(question);
            if !keys.insert(key) || !prompts.insert(question) {
                return None;
            }
            let options = item["options"]
                .as_array()?
                .iter()
                .map(|opt| {
                    Some(ApprovalQuestionOption {
                        label: nonempty(&opt["label"])?.to_owned(),
                        description: nonempty(&opt["description"]).map(str::to_owned),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            if options.is_empty()
                || options.len() > 24
                || options
                    .iter()
                    .map(|option| &option.label)
                    .collect::<HashSet<_>>()
                    .len()
                    != options.len()
            {
                return None;
            }
            Some(ApprovalQuestion {
                key: key.to_owned(),
                question: question.to_owned(),
                header: nonempty(&item["header"]).map(str::to_owned),
                options,
                multi_select: item["multiSelect"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalDecision {
    AllowOnce,
    AlwaysAllowSession,
    Deny {
        reason: Option<String>,
    },
    Answer {
        answers: BTreeMap<String, ApprovalAnswer>,
    },
    ApprovePlan {
        accept_edits: bool,
    },
    KeepPlanning {
        message: String,
    },
    Fallback,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplyPreview {
    pub id: String,
    pub text: String,
    pub completed_at_ms: i64,
    pub dismissed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeReceiptState {
    Confirmed,
    Failed,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeReceipt {
    pub id: String,
    pub agent: AgentKind,
    pub session_id: String,
    pub state: NativeReceiptState,
    pub decided_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalHistoryEntry {
    pub id: String,
    pub session_id: String,
    pub agent: AgentKind,
    pub tool_name: String,
    pub summary: String,
    pub outcome: ApprovalOutcome,
    pub reason: Option<String>,
    pub risk_level: RiskLevel,
    pub decided_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllowRuleView {
    pub scope: RuleScope,
    pub session_id: Option<String>,
    pub tool_name: String,
}
