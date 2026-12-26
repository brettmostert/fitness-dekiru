//! Plan rules: which session comes next.

use crate::model::{Plan, PlanSession};

/// The first session in plan order not yet passed (done or skipped); None once the plan is through.
pub fn next_session<'a>(plan: &'a Plan, passed: &[u32]) -> Option<PlanSession<'a>> {
    plan.sessions().into_iter().find(|s| !passed.contains(&s.ordinal))
}

// Each session has a date: the plan's week 1 starts on the Monday `start` (days since
// 1970-01-01), and a session falls on its week and weekday.

/// The sessions on a calendar day, done or not.
pub fn on_day<'a>(plan: &'a Plan, start: i64, day: i64) -> Vec<PlanSession<'a>> {
    plan.sessions().into_iter().filter(|s| s.date(start) == day).collect()
}

/// Sessions whose day has gone by without being done or skipped.
pub fn missed<'a>(plan: &'a Plan, start: i64, today: i64, passed: &[u32]) -> Vec<PlanSession<'a>> {
    plan.sessions().into_iter().filter(|s| s.date(start) < today && !passed.contains(&s.ordinal)).collect()
}

/// The sessions after today, in order, not yet passed: the first is "next".
pub fn upcoming<'a>(plan: &'a Plan, start: i64, today: i64, passed: &[u32]) -> Vec<PlanSession<'a>> {
    plan.sessions().into_iter().filter(|s| s.date(start) > today && !passed.contains(&s.ordinal)).collect()
}
