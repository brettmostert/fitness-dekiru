//! Plan rules: which session comes next.

use crate::model::{Plan, PlanSession};

/// The next session follows plan order, not the calendar: the first scheduled workout without a
/// finished, planned (not ad hoc) run.
pub fn next_session<'a>(plan: &'a Plan, done: &[u32]) -> Option<PlanSession<'a>> {
    plan.sessions().into_iter().find(|s| !done.contains(&s.ordinal))
}
