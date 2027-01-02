//! CONTRACT: only the lead architect changes this file (decision 0004).
//!
//! A [`Permit`] exists only because the Guard said yes. It cannot be built elsewhere:
//!
//! ```compile_fail,E0451
//! let permit = stayput_guard::Permit { effect: stayput_contracts::Effect::Unknown { tool: String::new() } };
//! ```
//!
//! and it cannot be copied:
//!
//! ```compile_fail,E0599
//! fn twice(permit: stayput_guard::Permit) { let _ = permit.clone(); }
//! ```

use stayput_contracts::{Answer, ApprovalRequest, Approver, DenyReason, Effect, Preview};

/// Permission for exactly one effect. Used up by the journal.
#[derive(Debug)]
#[must_use]
pub struct Permit {
    effect: Effect,
}

impl Permit {
    pub(crate) fn new(effect: Effect) -> Self {
        Self { effect }
    }

    #[must_use]
    pub fn effect(&self) -> &Effect {
        &self.effect
    }
}

/// The Guard wants a person to decide.
#[derive(Debug)]
#[must_use]
pub struct Pending {
    request: ApprovalRequest,
}

impl Pending {
    pub(crate) fn new(request: ApprovalRequest) -> Self {
        Self { request }
    }

    #[must_use]
    pub fn request(&self) -> &ApprovalRequest {
        &self.request
    }

    /// Asks the person. The permit covers the effect that was shown, nothing else.
    pub fn ask(self, approver: &mut dyn Approver, preview: &Preview) -> (Answer, Option<Permit>) {
        let answer = approver.ask(&self.request, preview);
        let permit = (answer == Answer::Approved).then(|| Permit::new(self.request.effect));
        (answer, permit)
    }
}

#[derive(Debug)]
#[must_use]
pub enum Verdict {
    Allow(Permit),
    Ask(Pending),
    Deny { effect: Effect, reason: DenyReason },
}
