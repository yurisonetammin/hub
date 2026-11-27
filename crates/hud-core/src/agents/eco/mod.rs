use crate::agents::types::{AccountQuotaView, ScanContext, ScanOutput, TrackerState};

pub mod cline_roo;
pub mod copilot;
pub mod deepseek;
pub mod devin;
pub mod droid;
pub mod glm_ark;
pub mod goose;
pub mod grok;
pub mod hermes;
pub mod kimi;
pub mod minimax;
pub mod openclaw;
pub mod pi;
pub mod plans_relays;
pub mod qoder;
pub mod qwen;
pub mod trae;
pub mod zcode;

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
    out.extend(plans_relays::scan(ctx, tracker));
    out
}

pub fn poll_accounts(ctx: &ScanContext) -> Vec<AccountQuotaView> {
    let mut out = Vec::new();
    out.extend(deepseek::poll_accounts(ctx));
    out.extend(trae::poll_accounts(ctx));
    out.extend(qoder::poll_accounts(ctx));
    out.extend(zcode::poll_accounts(ctx));
    out.extend(kimi::poll_accounts(ctx));
    out.extend(qwen::poll_accounts(ctx));
    out.extend(minimax::poll_accounts(ctx));
    out.extend(glm_ark::poll_accounts(ctx));
    out.extend(grok::poll_accounts(ctx));
    out.extend(copilot::poll_accounts(ctx));
    out.extend(cline_roo::poll_accounts(ctx));
    out.extend(goose::poll_accounts(ctx));
    out.extend(devin::poll_accounts(ctx));
    out.extend(droid::poll_accounts(ctx));
    out.extend(hermes::poll_accounts(ctx));
    out.extend(pi::poll_accounts(ctx));
    out.extend(openclaw::poll_accounts(ctx));
    out.extend(plans_relays::poll_accounts(ctx));
    out
}
