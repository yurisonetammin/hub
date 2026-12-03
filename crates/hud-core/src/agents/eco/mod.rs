use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};

pub mod cline_roo;
pub mod copilot;
pub mod deepseek;
pub mod devin;
pub mod droid;
pub mod glm_ark;
pub mod goose;
pub mod grok;
pub(crate) mod grok_weekly;
pub mod hermes;
pub mod kimi;
pub mod minimax;
pub mod openclaw;
pub mod pi;
pub mod plans_relays;
pub mod qoder;
pub mod qoder_auth;
pub(crate) mod qoder_parse;
pub mod qwen;
pub mod trae;
pub mod trae_auth;
pub mod zcode;
pub(crate) mod zcode_auth;

#[cfg(test)]
mod eco_tests;

pub fn scan(ctx: &ScanContext, tracker: &mut TrackerState) -> ScanOutput {
    let mut out = ScanOutput::default();
    out.extend(deepseek::scan(ctx, tracker));
    out.extend(trae::scan(ctx, tracker));
    out.extend(qoder::scan(ctx, tracker));
    out.extend(zcode::scan(ctx, tracker));
    out.extend(kimi::scan(ctx, tracker));
    out.extend(qwen::scan(ctx, tracker));
    out.extend(minimax::scan(ctx, tracker));
    out.extend(glm_ark::scan(ctx, tracker));
    out.extend(grok::scan(ctx, tracker));
    out.extend(copilot::scan(ctx, tracker));
    out.extend(cline_roo::scan(ctx, tracker));
    out.extend(goose::scan(ctx, tracker));
    out.extend(devin::scan(ctx, tracker));
    out.extend(droid::scan(ctx, tracker));
    out.extend(hermes::scan(ctx, tracker));
    out.extend(pi::scan(ctx, tracker));
    out.extend(openclaw::scan(ctx, tracker));
    out
}

pub(crate) const ACCOUNT_POLLERS: &[fn(&ScanContext) -> Vec<AccountQuotaView>] = &[
    deepseek::poll_accounts,
    trae::poll_accounts,
    qoder::poll_accounts,
    zcode::poll_accounts,
    kimi::poll_accounts,
    qwen::poll_accounts,
    minimax::poll_accounts,
    glm_ark::poll_accounts,
    grok::poll_accounts,
    copilot::poll_accounts,
    cline_roo::poll_accounts,
    goose::poll_accounts,
    devin::poll_accounts,
    droid::poll_accounts,
    hermes::poll_accounts,
    pi::poll_accounts,
    openclaw::poll_accounts,
];
