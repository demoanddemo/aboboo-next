//! PLY-009, PLY-040–044: shared plan library and per-workspace selections.

use super::{m3, AppService, AppServiceError, PlaybackSnapshot};
use el_repeat::{Loops, RepeatEvent, RepeatPlan};
use el_storage::Storage;

fn key(workspace: &str, field: &str) -> String {
    format!("repeat.{workspace}.{field}")
}

pub(super) fn restore(
    storage: &Storage,
    workspace: &str,
) -> Result<(RepeatPlan, Loops), AppServiceError> {
    let id: String = storage.get_setting(&key(workspace, "plan"))?;
    let loops = storage.get_setting(&key(workspace, "loops"))?;
    // TODO(Q-008): deleted or absent plans fall back to the simple preset.
    let plan = if id.is_empty() {
        RepeatPlan::simple()
    } else {
        m3::list_repeat_plans(storage)?
            .into_iter()
            .find(|p| p.id == id)
            .unwrap_or_default()
    };
    Ok((plan, loops))
}

impl AppService {
    fn plan_key(&self, field: &str) -> Result<String, AppServiceError> {
        let session = self
            .session
            .as_ref()
            .ok_or(AppServiceError::NoActiveSession)?;
        Ok(key(&session.workspace_id, field))
    }

    /// Select a saved or built-in plan for this workspace.
    ///
    /// # Errors
    /// Returns an error for unknown IDs, missing sessions or storage failures.
    pub fn set_repeat_plan(&mut self, id: &str) -> Result<PlaybackSnapshot, AppServiceError> {
        let plan = m3::list_repeat_plans(&self.storage)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| std::io::Error::other("unknown repeat plan"))?;
        self.storage
            .set_setting(&self.plan_key("plan")?, &plan.id)?;
        self.apply_repeat_event(RepeatEvent::SetPlan(plan))
    }

    /// Save and select a custom plan together (PLY-044).
    ///
    /// # Errors
    /// Fails for missing sessions, invalid input or database errors.
    pub fn save_repeat_plan(
        &mut self,
        plan: &RepeatPlan,
    ) -> Result<PlaybackSnapshot, AppServiceError> {
        let setting = self.plan_key("plan")?;
        let tx = self.storage.conn().unchecked_transaction()?;
        let saved = m3::save_custom_plan(&self.storage, plan)?;
        self.storage.set_setting(&setting, &saved.id)?;
        tx.commit()?;
        self.apply_repeat_event(RepeatEvent::SetPlan(saved))
    }

    /// Delete a custom plan and fall back to the simple preset if active.
    ///
    /// # Errors
    /// Fails for built-in or missing plans, missing sessions or database errors.
    pub fn delete_repeat_plan(&mut self, id: &str) -> Result<PlaybackSnapshot, AppServiceError> {
        let setting = self.plan_key("plan")?;
        let active = self
            .session
            .as_ref()
            .is_some_and(|s| s.repeat_state.plan.id == id);
        let tx = self.storage.conn().unchecked_transaction()?;
        if !m3::delete_custom_plan(&self.storage, id)? {
            return Err(std::io::Error::other("cannot delete this plan").into());
        }
        let simple = RepeatPlan::simple();
        if active {
            self.storage.set_setting(&setting, &simple.id)?;
        }
        tx.commit()?;
        if active {
            self.apply_repeat_event(RepeatEvent::SetPlan(simple))
        } else {
            self.poll_playback().ok_or(AppServiceError::NoActiveSession)
        }
    }

    /// Set the round count for the current workspace (PLY-040).
    ///
    /// # Errors
    /// Fails for invalid counts, missing sessions or database errors.
    pub fn set_loops(&mut self, loops: Loops) -> Result<PlaybackSnapshot, AppServiceError> {
        if matches!(loops, Loops::Count(0 | 100..)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "expected 1 to 99 rounds",
            )
            .into());
        }
        self.storage.set_setting(&self.plan_key("loops")?, &loops)?;
        if let Some(session) = self.session.as_mut() {
            session.saved_loops_before_region = None;
        }
        self.apply_repeat_event(RepeatEvent::SetLoops(loops))
    }
}
